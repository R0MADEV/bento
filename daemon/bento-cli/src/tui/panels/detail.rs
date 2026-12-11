//! What the pane shows, line by line, as last laid out: the folder picker
//! while adding a project, a file around a search result, or the changed
//! files with what is picked, found and gone to marked; on Docker and Notes,
//! the detail. Apart from `panels.rs` to keep it in budget.

use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::{docker_tab, Panel};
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
        _ => None,
    }
}

/// The furthest `lines`, wrapped `width` wide, scroll in `height` rows.
pub(super) fn end_of(lines: &[Line<'static>], width: u16, height: u16) -> usize {
    let wrapped = Paragraph::new(lines.to_vec()).wrap(Wrap { trim: false }).line_count(width);
    wrapped.saturating_sub(usize::from(height))
}

impl Panel {
    /// Reads the selected row's detail, or follows it when it is a live log.
    pub(super) async fn load_detail(&mut self) {
        let selected = self.selected().map(|entry| entry.key.clone());
        if let (Some(tasks), Some(path)) = (&mut self.tasks, &selected) {
            tasks.start_changes(path);
            tasks.dock.show(path).await;
            return;
        }
        if self.jira_detail() {
            return;
        }
        let Some(entry) = self.selected() else {
            self.detail.clear();
            return;
        };
        if self.tab == Tab::Docker && self.docker.following {
            let container = entry.key.clone();
            self.follow_log(&container);
            return;
        }
        let answer = match self.tab {
            Tab::Docker => docker_tab::logs(&entry.key, self.docker.errors_only).await,
            _ => Ok(listing::note::lines(entry.body.as_deref().unwrap_or_default())),
        };
        match answer {
            Ok(lines) => self.detail_arrived(lines),
            Err(error) => self.status = error.to_string(),
        }
    }

    /// A row's detail arrived: kept as the tab's pick for the next run, and
    /// a container's logs shown from their newest line, as a log is read.
    pub(super) fn detail_arrived(&mut self, lines: Vec<Line<'static>>) {
        self.detail = lines;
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
        let remembered = remembered_as(self.tab).and_then(remembered::picked);
        self.refresh(true).await;
        if let Some(key) = remembered {
            self.browser.selected = listing::reselect(&self.entries, Some(&key), self.browser.selected);
        }
        self.load_detail().await;
    }

    /// How far the Docker or Notes detail scrolls, as last laid out.
    pub(super) fn detail_end(&self) -> u16 {
        let (width, height) = self.pane.get();
        u16::try_from(end_of(&self.detail, width, height)).unwrap_or(u16::MAX)
    }

    /// The pane's lines `width` by `height`, and how far they are scrolled
    /// when they are the whole of them.
    pub(super) fn detail_lines(&self, width: u16, height: u16, focus_changes: bool) -> (Vec<Line<'static>>, u16) {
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
            None => (self.detail.clone(), self.browser.scroll.min(self.detail_end())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_counts_long_lines_as_the_rows_they_wrap_to() {
        let lines: Vec<Line<'static>> = vec![Line::raw("a".repeat(25)), Line::raw("b"), Line::raw("c")];
        // 3 + 1 + 1 rows at 10 wide, 2 of them on screen.
        assert_eq!(end_of(&lines, 10, 2), 3);
        assert_eq!(end_of(&lines, 40, 5), 0, "it all fits");
    }
}
