//! What each list shows: what passes the filter and which one is marked.
//!
//! Kept apart because these are the answers to "what am I looking at?" and "what am
//! I about to act on?", and mixing them up was exactly the bug: with a filter on, the row

use serde_json::Value;

use bento_review::file_filter;

use super::{FileFilter, ReviewState, SidebarTab};

impl ReviewState {
    /// What goes in the list: the files, and with the tree on the header
    /// of each folder before its own.
    pub(super) fn listed_files(&self) -> Vec<super::rows::TreeRow<'_>> {
        let files = self.visible_files();
        match self.tree {
            true => super::rows::grouped(&files),
            false => files.into_iter().map(super::rows::TreeRow::File).collect(),
        }
    }

    /// The files that pass the status filter (`f`) and the search (`/`).
    /// The desktop has its "Search files…" above the list; here `/`
    /// filtered branches and text but not this, so with ninety files there
    /// was no way to reach one by its name.
    pub(super) fn visible_files(&self) -> Vec<&Value> {
        let filtered = self.filtered_files();
        let mut visible = Vec::new();
        for &index in &filtered.shown {
            let Some(file) = self.files.get(index as usize) else { continue };
            visible.push(file);
        }
        visible
    }

    /// What the status filter and the search let through, by the core's rule
    /// (`bento_review::file_filter`), the one the desktop and the phone use.
    fn filtered_files(&self) -> file_filter::FilteredFiles {
        let filter = format!("{:?}", self.file_filter);
        let mark = super::filter_memo::mark(&self.files, &self.inline_comments, &filter, &self.file_search);
        self.filter_memo.borrow_mut().get(mark, || file_filter::filter(&self.filter_input(), self.file_filter, &self.file_search))
    }

    /// The files as the filters see them: their status, their path, and
    /// whether a comment is on them.
    fn filter_input(&self) -> Vec<file_filter::FilterFile> {
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let mut commented = std::collections::HashSet::new();
        for comment in &self.inline_comments {
            commented.insert(text(comment, "path"));
        }
        let mut input = Vec::new();
        for file in &self.files {
            let path = text(file, "path");
            input.push(file_filter::FilterFile { status: text(file, "status"), commented: commented.contains(&path), path });
        }
        input
    }

    /// `f`: the next of the filters offered.
    pub(super) fn next_file_filter(&self) -> FileFilter {
        let offered: Vec<FileFilter> = self.filter_counts().into_iter().map(|(filter, _)| filter).collect();
        super::format::next_filter(self.file_filter, &offered)
    }

    /// How many files there are of each kind, for the four filters the
    /// desktop always shows above the list. Counts over what passes the
    /// search: otherwise the numbers don't match the list below.
    pub(super) fn filter_counts(&self) -> Vec<(FileFilter, usize)> {
        let counts = self.filtered_files().counts;
        let count = |filter: FileFilter| match filter {
            FileFilter::All => counts.all,
            FileFilter::Added => counts.added,
            FileFilter::Modified => counts.modified,
            FileFilter::Deleted => counts.deleted,
            FileFilter::Commented => counts.commented,
        };
        file_filter::offered(&counts).into_iter().map(|filter| (filter, count(filter) as usize)).collect()
    }
}

/// A row of what the panel shows: a file, or a diff line of an
/// expanded one. The desktop expands the diff under its file and you navigate
/// it all together; this is that same list.
pub(super) enum PaneRow<'a> {
    File(&'a Value),
    /// A folder header, with the tree on.
    Dir(String),
    Diff { path: String, row: super::format::DiffRow },
    Split { path: String, row: super::format::SplitRow },
    /// A comment already posted, under the line it talks about.
    Comment(&'a Value),
}

impl ReviewState {
    /// The visible files, with the diff of the open ones under each.
    pub(super) fn pane_rows(&self) -> Vec<PaneRow<'_>> {
        self.pane_rows_window(0, usize::MAX)
    }

    /// Only the rows that fit on screen. Building them copies every line of every
    /// open diff, and with twenty-eight files of a thousand lines that was twenty-eight
    /// thousand copies per frame to show forty: scrolling
    /// dragged, and the more so the less filtered the list was.
    ///
    /// Files outside the window are only counted; the one that
    /// crosses it is built whole, which is the easiest to reason about and already
    /// leaves the work on one file instead of all of them.
    pub(super) fn pane_rows_window(&self, first: usize, count: usize) -> Vec<PaneRow<'_>> {
        self.reparse_if_needed();
        let parsed = self.parsed.borrow();
        let mut out: Vec<PaneRow<'_>> = Vec::new();
        let mut at = 0;
        for row in self.listed_files() {
            if out.len() >= count {
                break;
            }
            // A folder header is one more row, and expands nothing.
            let file = match row {
                super::rows::TreeRow::Dir(dir) => {
                    if at >= first && out.len() < count {
                        out.push(PaneRow::Dir(dir));
                    }
                    at += 1;
                    continue;
                }
                super::rows::TreeRow::File(file) => file,
            };
            let path = file.get("path").and_then(Value::as_str).unwrap_or("");
            let diff = parsed.rows.get(path);
            let block = 1 + diff.map(|rows| self.rows_of(path, rows)).unwrap_or(0);
            // Outside the window: knowing how much it takes is enough.
            if at + block <= first {
                at += block;
                continue;
            }
            let mut rows = vec![PaneRow::File(file)];
            if let Some(diff) = diff {
                for row in super::rows::pane_rows_of(self, path, diff) {
                    let line = row_line(&row);
                    rows.push(row);
                    // That line's ones go right below, which is where they're read.
                    for comment in self.comments_on(path, line) {
                        rows.push(PaneRow::Comment(comment));
                    }
                }
            }
            for (offset, row) in rows.into_iter().enumerate() {
                if at + offset >= first && out.len() < count {
                    out.push(row);
                }
            }
            at += block;
        }
        out
    }

    /// How many rows a file's diff contributes, with its comments.
    fn rows_of(&self, path: &str, diff: &[super::format::DiffRow]) -> usize {
        let lines = match self.split {
            // Split, a deletion and the addition that replaces it are one row.
            true => super::format::split_rows(diff.to_vec()).len(),
            false => diff.len(),
        };
        lines + self.comments_in(path, diff)
    }

    /// How many comments fall inside this diff. It used to be asked per
    /// line, i.e. every line times every comment: twenty-eight thousand
    /// times seven to count a few rows. Almost no file has
    /// comments, so that's checked first.
    fn comments_in(&self, path: &str, diff: &[super::format::DiffRow]) -> usize {
        let mut mine: Vec<&Value> = Vec::new();
        for comment in &self.inline_comments {
            if comment.get("path").and_then(Value::as_str) != Some(path) {
                continue;
            }
            mine.push(comment);
        }
        if mine.is_empty() {
            return 0;
        }
        let mut lines = std::collections::HashSet::new();
        for row in diff {
            let Some(line) = row.new_no else { continue };
            lines.insert(line);
        }
        let mut count = 0;
        for comment in mine {
            let Some(line) = bento_review::pr::comment_line(comment) else { continue };
            if lines.contains(&line) {
                count += 1;
            }
        }
        count
    }

    /// How many rows there are, without building them. Building them copies every line
    /// of every open diff, and moving through the list only needs the number: with a
    /// trackpad gesture it was thirty copies of everything to go down fifteen rows.
    pub(in crate::tui) fn pane_rows_len(&self) -> usize {
        self.reparse_if_needed();
        if let Some(len) = self.parsed.borrow().len {
            return len;
        }
        let total = self.count_rows();
        self.parsed.borrow_mut().len = Some(total);
        total
    }

    fn count_rows(&self) -> usize {
        let parsed = self.parsed.borrow();
        let mut total = 0;
        for row in self.listed_files() {
            total += 1;
            let super::rows::TreeRow::File(file) = row else { continue };
            let Some(path) = file.get("path").and_then(Value::as_str) else { continue };
            let Some(diff) = parsed.rows.get(path) else { continue };
            total += self.rows_of(path, diff);
        }
        total
    }

    /// Splits the diffs again only if what's visible changed. Splitting them is the
    /// expensive part —three quarters of the drawing cost— and between one frame and
    /// the next almost nothing ever changes.
    fn reparse_if_needed(&self) {
        let mark = self.parse_mark();
        if self.parsed.borrow().mark == mark {
            return;
        }
        let mut parsed = self.parsed.borrow_mut();
        // The total is counted with this, so it expires with this.
        parsed.len = None;
        parsed.rows = self
            .expanded
            .iter()
            .map(|(path, diff)| (path.clone(), super::format::diff_rows(&self.filtered(diff))))
            .collect();
        parsed.parses += 1;
        parsed.mark = mark;
    }

    /// The fingerprint of what's cached: which files are expanded, with which diff,
    /// and with which search they were split.
    fn parse_mark(&self) -> String {
        let mut open: Vec<String> = self
            .expanded
            .iter()
            .map(|(path, diff)| format!("{path}:{}", diff.len()))
            .collect();
        open.sort();
        // The filter, the two columns and the comments don't change how a
        // diff is split, but they do change how many rows come out, and the total is
        // cached with this too.
        format!(
            "{}|{}|{:?}|{}|{}|{}",
            open.join(","),
            self.file_search,
            self.file_filter,
            self.split,
            self.tree,
            self.inline_comments.len(),
        )
    }

    /// How many times the diffs have been split, for the tests.
    #[cfg(test)]
    pub(in crate::tui::review) fn diffs_parsed(&self) -> usize {
        self.parsed.borrow().parses
    }

    /// The wheel moves whatever is under the pointer: the report if it's over
    /// the drawer, otherwise that zone's list. The TUI captures the mouse, so
    /// the terminal doesn't handle the wheel — without this it does nothing.
    pub(in crate::tui) fn scroll_wheel(&mut self, column: u16, sidebar_width: u16, total: u16, step: i16) {
        // Closed it takes nothing: going by the configured width, the wheel over
        // the right of the panel moved a report that isn't on screen.
        let drawer = match self.drawer_open {
            true => self.drawer_width,
            false => 0,
        };
        let on_drawer = drawer > 0 && column >= total.saturating_sub(drawer);
        if on_drawer {
            self.scroll_drawer(step);
            return;
        }
        match column < sidebar_width {
            true => self.select_sidebar_by(step),
            // Scrolling carries the marked row along: it's the one that gets commented
            // and the one that says where you are. The view follows it, centring it.
            false => self.select_file_by(step),
        }
    }

    /// Moves the files panel cursor without leaving the list.
    pub(in crate::tui) fn select_file_by(&mut self, delta: i16) {
        let last = self.pane_rows_len().saturating_sub(1);
        self.files_selected = self.files_selected.saturating_add_signed(delta as isize).min(last);
        // Moving isn't selecting: the drag anchor stayed set
        // from the previous click and scrolling kept marking everything
        // in between, as if you were picking lines to comment on.
        self.drag_anchor = None;
    }

    /// Same for the rail list, whichever tab is open.
    pub(in crate::tui) fn select_sidebar_by(&mut self, delta: i16) {
        let current = match self.sidebar_tab {
            SidebarTab::Projects => self.projects_selected,
            SidebarTab::Branches => self.branches_selected,
            SidebarTab::Prs => self.prs_selected,
            SidebarTab::Reviews => self.runs_selected,
        };
        let last = self.sidebar_len().saturating_sub(1);
        self.select_sidebar(current.saturating_add_signed(delta as isize).min(last));
    }

    /// The rows that carry a comment, in order. It's what's needed
    /// to go to the next one without going down line by line: in a sixty-file
    /// PR, finding them by hand isn't finding them.
    pub(in crate::tui) fn comment_rows(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        for (index, row) in self.pane_rows().iter().enumerate() {
            if !matches!(row, PaneRow::Comment(_)) {
                continue;
            }
            rows.push(index);
        }
        rows
    }

    /// Whether a file's diff is expanded under its row.
    pub(super) fn is_expanded(&self, path: &str) -> bool {
        self.expanded.contains_key(path)
    }

    /// The comments posted on a line of a file.
    fn comments_on(&self, path: &str, line: Option<u64>) -> Vec<&Value> {
        let mut found = Vec::new();
        if line.is_none() {
            return found;
        }
        for comment in &self.inline_comments {
            let same_file = comment.get("path").and_then(Value::as_str) == Some(path);
            // `line` comes as null when the line is no longer in the new
            // version; GitHub then keeps the one it had when commented.
            let is_on_the_line = same_file && bento_review::pr::comment_line(comment) == line;
            if !is_on_the_line {
                continue;
            }
            found.push(comment);
        }
        found
    }

    /// Whether a comment's thread is resolved on GitHub.
    pub(super) fn is_resolved(&self, id: u64) -> bool {
        bento_review::threads::resolved_comment_ids(&self.threads).contains(&id)
    }

    /// The marked row's comment, to reply to or withdraw it.
    pub(in crate::tui) fn selected_comment(&self) -> Option<u64> {
        comment_id_at(&self.row_at(self.files_selected), 0)
    }

    /// A single row, without building the ones above: what the
    /// "what am I on?" questions need.
    pub(super) fn row_at(&self, index: usize) -> Vec<PaneRow<'_>> {
        self.pane_rows_window(index, 1)
    }

    /// The marked row's file, whether its own row or one of its diff is marked.
    pub(super) fn selected_path(&self) -> Option<String> {
        match self.row_at(self.files_selected).first()? {
            PaneRow::File(file) => file.get("path").and_then(Value::as_str).map(String::from),
            PaneRow::Diff { path, .. } | PaneRow::Split { path, .. } => Some(path.clone()),
            PaneRow::Comment(c) => c.get("path").and_then(Value::as_str).map(String::from),
            PaneRow::Dir(_) => None,
        }
    }

    /// The lines the selection spans, if it spans more than one. GitHub
    /// wants them in order —first before last—, and dragging
    /// upwards gives them reversed.
    pub(in crate::tui) fn comment_range(&self) -> Option<(u64, u64)> {
        let anchor = self.drag_anchor?;
        let from = row_line(self.row_at(anchor).first()?)?;
        let to = row_line(self.row_at(self.files_selected).first()?)?;
        let (first, last) = match from <= to {
            true => (from, to),
            false => (to, from),
        };
        (first != last).then_some((first, last))
    }



    /// The new file's line under the cursor, if it's over a diff line.
    pub(super) fn selected_diff_line(&self) -> Option<u64> {
        row_line(self.row_at(self.files_selected).first()?)
    }

    /// Fire-and-forget: saves the reviewed list for this project+base.
    pub(in crate::tui) fn header_lines(&self) -> u16 {
        // The width only affects how the project path is shortened, never how
        // many lines there are.
        super::rail_header::header(self, 22).len() as u16
    }

    /// How many rows the rail is showing for the tab that is open. The click
    /// handler needs it to reject clicks past the end of the list.
    pub(in crate::tui) fn sidebar_len(&self) -> usize {
        match self.sidebar_tab {
            SidebarTab::Projects if self.browsing_folders => self.browse_dirs.len(),
            SidebarTab::Projects => self.projects.len() + 1,
            SidebarTab::Branches => self.visible_branches().len(),
            SidebarTab::Prs => self.prs.len(),
            SidebarTab::Reviews => self.run_rows().len(),
        }
    }

    /// How many saved reviews the history is showing, for the same reason.
    pub(in crate::tui) fn checkpoints_len(&self) -> usize {
        self.checkpoints.len()
    }

    /// Picks one of them, ignoring a row that is not there.
    pub(in crate::tui) fn select_checkpoint(&mut self, index: usize) {
        if index < self.checkpoints.len() {
            self.checkpoints_selected = index;
        }
    }

    /// Moves the selection of the open tab, ignoring a row that is not there.
    /// Each tab keeps its own cursor, so switching back finds it where it was.
    pub(in crate::tui) fn select_sidebar(&mut self, index: usize) {
        if index >= self.sidebar_len() {
            return;
        }
        match self.sidebar_tab {
            SidebarTab::Projects => self.projects_selected = index,
            SidebarTab::Branches => self.branches_selected = index,
            SidebarTab::Prs => self.prs_selected = index,
            SidebarTab::Reviews => self.runs_selected = index,
        }
    }

    /// The marked branch: from the list being shown, not the whole
    /// list. With a filter on, row 0 of what you see isn't row 0 of
    /// all of them — another branch got picked, and the files were that other one's.
    pub(super) fn selected_branch(&self) -> Option<String> {
        self.visible_branches().get(self.branches_selected).map(|b| (*b).clone())
    }

    /// The branches that pass the filter typed with `/`.
    pub(super) fn visible_branches(&self) -> Vec<&String> {
        let needle = self.search.to_lowercase();
        let mut visible = Vec::new();
        for branch in &self.branches {
            let is_found = needle.is_empty() || branch.to_lowercase().contains(&needle);
            if !is_found {
                continue;
            }
            visible.push(branch);
        }
        visible
    }

    /// The text with only the lines that contain the search. Applied to a
    /// file's diff, a PR's, and the review output.
    pub(super) fn filtered(&self, text: &str) -> String {
        if self.file_search.is_empty() {
            return text.to_string();
        }
        let needle = self.file_search.to_lowercase();
        let mut kept: Vec<&str> = Vec::new();
        for line in text.lines() {
            if !line.to_lowercase().contains(&needle) {
                continue;
            }
            kept.push(line);
        }
        kept.join("\n")
    }
}

/// A row's new-file line, which in the split view is the right
/// column's: it's the one GitHub anchors comments to.
pub(super) fn row_line(row: &PaneRow<'_>) -> Option<u64> {
    match row {
        PaneRow::Diff { row, .. } => row.new_no,
        PaneRow::Split { row, .. } => row.right.as_ref().and_then(|r| r.new_no),
        PaneRow::File(_) | PaneRow::Comment(_) | PaneRow::Dir(_) => None,
    }
}

/// A row's comment id, if that row is a comment.
pub(super) fn comment_id_at(rows: &[PaneRow<'_>], index: usize) -> Option<u64> {
    match rows.get(index)? {
        PaneRow::Comment(c) => c.get("id").and_then(Value::as_u64),
        _ => None,
    }
}

impl ReviewState {
    /// Fetches again what's visible right now: the files and the sidebar's
    /// active tab. Without this, a commit or a `git add` made in another
    /// terminal didn't show up until leaving and coming back in.
    pub(in crate::tui) fn request_refresh(&mut self) {
        self.request_files();
        let tab = std::mem::replace(&mut self.sidebar_tab, super::SidebarTab::Branches);
        self.request_sidebar_tab(tab);
    }
}
