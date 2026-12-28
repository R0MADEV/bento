//! What the pane shows, line by line, as last laid out: the folder picker
//! while adding a project, a file around a search result, or the changed
//! files with what is picked, found and gone to marked; on Docker and Notes,
//! the detail. Apart from `panels.rs` to keep it in budget.

use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::Panel;
use crate::tui::code_search::{self, CodeSearch};
use crate::tui::tasks::TasksState;
use crate::tui::nav::Tab;
use super::remembered;
use crate::tui::{add_project, code_selection, listing};

/// Where the tab's own name is kept for its last pick: Docker and Notes.
fn remembered_as(tab: Tab) -> Option<&'static str> {
    match tab {
        Tab::Docker => Some("docker"),
        Tab::Notes => Some("notes"),
        Tab::Rules => Some("rules"),
        _ => None,
    }
}

/// The furthest `lines`, wrapped `width` wide, scroll in `height` rows.
pub(super) fn end_of(lines: &[Line<'static>], width: u16, height: u16) -> usize {
    let wrapped = Paragraph::new(borrowed(lines)).wrap(Wrap { trim: false }).line_count(width);
    wrapped.saturating_sub(usize::from(height))
}

/// `lines` borrowing their text, to draw or measure them without copying
/// every line of a log.
pub(super) fn borrowed<'a>(lines: &'a [Line<'static>]) -> Vec<Line<'a>> {
    let mut shown = Vec::with_capacity(lines.len());
    for line in lines {
        let mut spans = Vec::with_capacity(line.spans.len());
        for span in &line.spans {
            spans.push(Span::styled(span.content.as_ref(), span.style));
        }
        shown.push(Line { spans, style: line.style, alignment: line.alignment });
    }
    shown
}

/// (revision, width, height) and the end measured for them.
type Measured = ((u64, u16, u16), usize);

/// The Docker or Notes detail, and how far it scrolls as last measured. A
/// live log is measured on every frame and after every batch, and each
/// measure wrapped a copy of all its lines.
#[derive(Default)]
pub(super) struct Detail {
    lines: Vec<Line<'static>>,
    revision: u64,
    end: std::cell::Cell<Option<Measured>>,
    /// How many times it was measured, for the tests.
    measured: std::cell::Cell<usize>,
}

impl Detail {
    pub(super) fn set(&mut self, lines: Vec<Line<'static>>) {
        self.lines = lines;
        self.revision += 1;
    }

    pub(super) fn lines(&self) -> &[Line<'static>] {
        &self.lines
    }

    /// The furthest it scrolls, `width` by `height`: measured again only
    /// when the lines or the size changed.
    pub(super) fn end(&self, width: u16, height: u16) -> usize {
        let key = (self.revision, width, height);
        if let Some((measured_for, end)) = self.end.get() {
            if measured_for == key {
                return end;
            }
        }
        self.measured.set(self.measured.get() + 1);
        let end = end_of(&self.lines, width, height);
        self.end.set(Some((key, end)));
        end
    }
}

impl Panel {
    /// Reads the selected row's detail. A task's dock, a live log or a
    /// container's logs are fetched once the row stays picked (`settled`):
    /// each fetched on the way made a held arrow lag behind.
    pub(super) async fn load_detail(&mut self) {
        let selected = self.selected().map(|entry| entry.key.clone());
        if let (Some(tasks), Some(path)) = (&mut self.tasks, &selected) {
            tasks.start_changes(path);
            // Another task's terminal is not shown under this one meanwhile.
            if !tasks.dock.is_on(path) {
                tasks.dock.let_go();
            }
            self.settle.want(path.clone(), std::time::Instant::now());
            return;
        }
        if self.jira_detail() || self.rule_detail().await {
            return;
        }
        let Some(entry) = self.selected() else {
            self.detail.set(Vec::new());
            self.settle.forget();
            return;
        };
        if self.tab == Tab::Docker {
            let container = entry.key.clone();
            self.settle.want(container, std::time::Instant::now());
            return;
        }
        let lines = listing::note::lines(entry.body.as_deref().unwrap_or_default());
        self.detail_arrived(lines);
    }

    /// A row's detail arrived: kept as the tab's pick for the next run, and
    /// a container's logs shown from their newest line, as a log is read.
    pub(super) fn detail_arrived(&mut self, lines: Vec<Line<'static>>) {
        self.detail.set(lines);
        if self.tab == Tab::Docker {
            self.browser.scroll = u16::MAX;
        }
        let picked = self.selected().map(|entry| entry.key.clone());
        if let (Some(tab), Some(key)) = (remembered_as(self.tab), picked) {
            remembered::pick(tab, &key);
        }
    }

    /// The first read of the list, on the row picked last time if it is
    /// still there. Read before the list arrives: its first row, picked
    /// meanwhile, is kept as the pick too.
    pub(super) async fn first_read(&mut self) {
        // Docker and Notes are read off the loop, landing on that row.
        if super::listed::lists_off_loop(self.tab) {
            self.wanted = remembered_as(self.tab).and_then(remembered::picked);
            self.start_listing();
            return;
        }
        self.refresh(true).await;
        self.load_detail().await;
    }

    /// How far the Docker or Notes detail scrolls, as last laid out.
    pub(super) fn detail_end(&self) -> u16 {
        let (width, height) = self.pane.get();
        u16::try_from(self.detail.end(width, height)).unwrap_or(u16::MAX)
    }

    /// The pane's lines `width` by `height`, and how far they are scrolled
    /// when they are the whole of them.
    pub(super) fn detail_lines(&self, width: u16, height: u16, focus_changes: bool) -> (Vec<Line<'_>>, u16) {
        if self.help {
            return (crate::tui::shortcuts::lines(self.place(focus_changes)), 0);
        }
        // Jira's board, or a list to pick from over it.
        if let Some(lines) = self.jira_pane(width, height) {
            return (lines, 0);
        }
        match &self.tasks {
            // Adding a project, the pane is its folder picker.
            Some(TasksState { adding: Some(adding), .. }) => (add_project::pane_lines(adding, usize::from(height)), 0),
            // A result outside the diff: the file around it, in the same pane.
            Some(TasksState { search: Some(CodeSearch { look: Some(look), .. }), .. }) => (code_search::look_lines(look, usize::from(height)), 0),
            // The changed files are built only for the rows on screen: a task
            // can have thousands of diff lines open, and this runs on every draw.
            Some(tasks) => {
                let from = usize::from(self.browser.scroll);
                let mut lines = tasks.changes.visible(width, focus_changes, from, usize::from(height));
                if let Some(selection) = tasks.changes.selection {
                    code_selection::mark(&mut lines, from, selection);
                }
                if let Some(search) = &tasks.search {
                    code_search::mark_matches(&mut lines, search.query.trim());
                }
                if let Some(spot) = tasks.changes.spot_line(width) {
                    code_search::mark_spot(&mut lines, from, spot);
                }
                (lines, 0)
            }
            // Docker's logs open on their end, which is only known here.
            None => (borrowed(self.detail.lines()), self.browser.scroll.min(self.detail_end())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_is_measured_once_until_the_lines_or_the_size_change() {
        let mut detail = Detail::default();
        detail.set(vec![Line::raw("a".repeat(25)), Line::raw("b"), Line::raw("c")]);
        assert_eq!(detail.end(10, 2), 3);
        assert_eq!(detail.end(10, 2), 3);
        assert_eq!(detail.measured.get(), 1, "drawn again, it is not measured again");
        assert_eq!(detail.end(40, 2), 1);
        detail.set(vec![Line::raw("d")]);
        assert_eq!(detail.end(40, 2), 0);
        assert_eq!(detail.measured.get(), 3);
    }

    #[test]
    fn borrowed_lines_keep_their_text_and_style() {
        use ratatui::style::{Color, Style};
        use ratatui::text::Span;
        let lines = vec![Line::from(vec![Span::styled(String::from("err"), Style::new().fg(Color::Red)), Span::raw(String::from(" boom"))])];
        let shown = borrowed(&lines);
        assert_eq!(shown, lines);
        assert!(matches!(shown[0].spans[0].content, std::borrow::Cow::Borrowed(_)), "the text is not copied");
    }

    #[test]
    fn the_end_counts_long_lines_as_the_rows_they_wrap_to() {
        let lines: Vec<Line<'static>> = vec![Line::raw("a".repeat(25)), Line::raw("b"), Line::raw("c")];
        // 3 + 1 + 1 rows at 10 wide, 2 of them on screen.
        assert_eq!(end_of(&lines, 10, 2), 3);
        assert_eq!(end_of(&lines, 40, 5), 0, "it all fits");
    }
}
