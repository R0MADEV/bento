//! Key handling for the Review tab, one handler per view. Every handler

use crossterm::event::{Event, KeyCode, KeyEventKind};
use serde_json::{json, Value};

use super::format::{next_agent, next_optional_agent};
use super::{Focus, InputPurpose, ReviewState, SidebarTab};
use crate::i18n::{t, tf};

impl ReviewState {
    /// Opens the search with whatever was already typed, so it can be refined.
    /// Opens the filter for where you are: the rail filters branches, the right
    /// side filters files and lines. Two different things, like the two fields of
    /// the desktop panel.
    fn start_search(&mut self) {
        let on_files = !matches!(self.focus, Focus::Sidebar);
        self.input_purpose = Some(match on_files {
            true => InputPurpose::FileSearch,
            false => InputPurpose::Search,
        });
        self.input = match on_files { true => self.file_search.clone(), false => self.search.clone() };
    }

    /// Handles one input event. Returns `true` if the panel should switch
    /// back to the terminals list.
    pub(crate) async fn handle_event(&mut self, event: Event) -> bool {
        // A paste goes into the open box, whole; with none open it is not a
        // string of shortcuts.
        if let Event::Paste(text) = &event {
            if self.input_purpose.is_some() {
                self.input.push_str(&crate::tui::rail::pasted_line(text));
            }
            return false;
        }
        let Event::Key(key) = event else { return false };
        if key.kind != KeyEventKind::Press {
            return false;
        }
        if self.input_purpose.is_some() {
            self.handle_text_input(key.code).await;
            return false;
        }
        // `?` opens every key, `?` or Esc close them; while they show, other
        // keys wait, as in the other tabs.
        if self.help {
            self.help = !matches!(key.code, KeyCode::Char('?') | KeyCode::Esc);
            return false;
        }
        if key.code == KeyCode::Char('?') {
            self.help = true;
            return false;
        }
        self.handle_browse_key(key.code).await
    }

    pub(super) async fn handle_browse_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Left => { self.focus_left(); false }
            KeyCode::Right => { self.focus_right(); false }
            // While one runs `r` does nothing, like `a`: a second run orphaned the first.
            KeyCode::Char('r') if !self.running => { self.start_run(); false }
            KeyCode::Char('g') => { self.agent = next_agent(&self.agent); false }
            // The extra passes only mean anything while comparing, so picking
            // one turns compare on rather than silently doing nothing.
            KeyCode::Char('G') => {
                self.secondary = next_optional_agent(self.secondary.as_deref());
                self.compare = true;
                false
            }
            KeyCode::Char('t') => {
                self.tertiary = next_optional_agent(self.tertiary.as_deref());
                self.compare = true;
                false
            }
            KeyCode::F(5) => { self.request_refresh(); false }
            // F3 as well as `/`: on a Spanish keyboard the slash is Shift+7 and in
            // some layouts it doesn't come through, so search was left without a
            // key. F3 is the same key that searches in the terminals tab.
            KeyCode::F(3) | KeyCode::Char('/') => { self.start_search(); false }
            KeyCode::Char('x') => { self.compare = !self.compare; false }
            KeyCode::Char('w') => { self.toggle_drawer(); false }
            // To the next and previous comment, like the desktop's arrows:
            // in a large PR you can't find them by hand.
            KeyCode::Char('.') => { self.jump_to_comment(true).await; false }
            KeyCode::Char(',') => { self.jump_to_comment(false).await; false }
            // The PR actions, where the PR is read. Only with one open:
            // without it, `a` is still asking the review.
            KeyCode::Char('y') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("APPROVE"));
                self.input.clear();
                false
            }
            KeyCode::Char('n') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("REQUEST_CHANGES"));
                self.input.clear();
                false
            }
            KeyCode::Char('m') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("COMMENT"));
                self.input.clear();
                false
            }
            // `a` acts on what the drawer shows: a review shown over the PR is
            // asked (below), the PR shown is commented on.
            KeyCode::Char('a') if self.current_pr.is_some() && !self.asks_review() => { self.start_pr_comment(); false }
            // Two columns: what was there and what is there, side by side.
            // To the clipboard, like the desktop's two buttons. Upper
            // case: `c` is the context and `r` runs the review.
            KeyCode::Char('C') => { self.copy_from_file(super::Copy::Diff); false }
            // In the editor, like the desktop's button.
            KeyCode::Char('E') => { self.open_in_editor(); false }
            // Comment on the whole file, the other button in its header.
            KeyCode::Char('A') => { self.start_file_comment(); false }
            KeyCode::Char('R') => { self.copy_from_file(super::Copy::Path); false }
            // Reread alone, like the desktop's eye.
            KeyCode::Char('u') => {
                self.auto_refresh = !self.auto_refresh;
                self.last_refresh = None;
                false
            }
            // Grouped by folder, like the desktop's tree button.
            KeyCode::Char('l') => {
                self.tree = !self.tree;
                self.files_selected = 0;
                self.drag_anchor = None;
                false
            }
            KeyCode::Char('2') => {
                self.split = !self.split;
                // Split, a replacement is one row and not two: the cursor was
                // left pointing below the end of the list.
                self.select_file_by(0);
                false
            }
            // The saved reviews, in the drawer where their reports live. The
            // rail had a second copy of this list whose Enter ignored the run
            // id, so it opened the newest review of that branch rather than
            // the one you picked.
            KeyCode::Char('h') => { self.toggle_history(); false }
            KeyCode::Char('P') => { self.toggle_pr_view(); false }
            // Asking about the report used to belong to the full-screen view;
            // the report is in the drawer now, so the key lives here.
            KeyCode::Char('a') if !self.running && !self.output.is_empty() => { self.start_asking(); false }
            KeyCode::Char('c') if self.running => { self.cancel_run(); false }
            // Over a diff line, `c` comments on it; the review context is
            // still written with `c` from anywhere else.
            KeyCode::Char('c') if matches!(self.focus, Focus::Files) && self.selected_diff_line().is_some() => {
                self.start_inline_comment();
                false
            }
            KeyCode::Char('c') => {
                self.input_purpose = Some(InputPurpose::Context);
                self.input = self.context.clone();
                false
            }
            KeyCode::Char('o') => { self.request_sidebar_tab(SidebarTab::Projects); false }
            KeyCode::Char('b') => { self.request_sidebar_tab(SidebarTab::Branches); false }
            KeyCode::Char('p') => { self.request_sidebar_tab(SidebarTab::Prs); false }
            KeyCode::Up | KeyCode::Down | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('f') | KeyCode::Char('d') | KeyCode::Char('v') | KeyCode::Char('z') | KeyCode::Char('e') | KeyCode::PageUp | KeyCode::PageDown => {
                match self.focus {
                    Focus::Sidebar => self.handle_sidebar_key(code).await,
                    Focus::Files => self.handle_files_key(code).await,
                    // Arrows scroll the report; there is nothing to select in
                    // it, and everything else belongs to the panel.
                    // Listing past reviews, the arrows move a selection and
                    // Enter opens one; showing a report, they scroll it.
                    Focus::Drawer if self.showing_history => {
                        match code {
                            KeyCode::Up => self.checkpoints_selected = self.checkpoints_selected.saturating_sub(1),
                            KeyCode::Down => {
                                if self.checkpoints_selected + 1 < self.checkpoints.len() {
                                    self.checkpoints_selected += 1;
                                }
                            }
                            KeyCode::Enter => self.open_selected_review().await,
                            KeyCode::Char('d') => self.delete_selected_review().await,
                            _ => {}
                        }
                        false
                    }
                    Focus::Drawer => {
                        match code {
                            KeyCode::Up => self.scroll_drawer(-1),
                            KeyCode::Down => self.scroll_drawer(1),
                            KeyCode::PageUp => self.scroll_drawer(-10),
                            KeyCode::PageDown => self.scroll_drawer(10),
                            _ => {}
                        }
                        false
                    }
                }
            }
            KeyCode::Tab | KeyCode::Char('q') | KeyCode::Esc => true,
            _ => false,
        }
    }

    async fn handle_sidebar_key(&mut self, code: KeyCode) -> bool {
        // A page is ten rows in any of the three tabs: with
        // forty-five branches, going one by one is no way to get there.
        if matches!(code, KeyCode::PageUp | KeyCode::PageDown) {
            self.select_sidebar_by(if code == KeyCode::PageUp { -10 } else { 10 });
            return false;
        }
        match self.sidebar_tab {
            SidebarTab::Projects => match code {
                KeyCode::Up => { self.projects_selected = self.projects_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    if self.projects_selected + 1 < self.browse_dirs.len() { self.projects_selected += 1; }
                    false
                }
                // Enter goes into the folder; space keeps the one you're
                // looking at. Same gesture as the phone's browser.
                KeyCode::Enter => {
                    if let Some(name) = self.browse_dirs.get(self.projects_selected).cloned() {
                        self.browse_path = match name.as_str() {
                            ".." => self.browse_path.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| self.browse_path.clone()),
                            name => self.browse_path.join(name),
                        };
                        self.refresh_browse();
                    }
                    false
                }
                // Space picks the marked folder, which is what a picker
                // does: going into it to then pick it was an extra step,
                // and not one you'd guess.
                KeyCode::Char(' ') => {
                    let chosen = match self.browse_dirs.get(self.projects_selected).map(String::as_str) {
                        Some("..") => self.browse_path.parent().map(std::path::Path::to_path_buf),
                        Some(name) => Some(self.browse_path.join(name)),
                        None => Some(self.browse_path.clone()),
                    };
                    let Some(chosen) = chosen else { return false };
                    // Without a repository there's nothing to review, and git would
                    // answer with its own error pasted into the panel.
                    if !bento_review::branches::has_git_folder(&chosen) {
                        self.status = tf("{folder} no es un repositorio git", &[("folder", &chosen.display())]);
                        return false;
                    }
                    self.open_project(chosen.display().to_string());
                    false
                }
                _ => false,
            },
            SidebarTab::Branches => match code {
                KeyCode::Up => { self.branches_selected = self.branches_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    // Against the visible ones: with a filter, going further down left
                    // the cursor outside the list.
                    if self.branches_selected + 1 < self.visible_branches().len() {
                        self.branches_selected += 1;
                    }
                    false
                }
                // Enter reviews that branch against the base, which is what the
                // desktop list does. It used to set it as base, so the
                // same row did different things in each client.
                KeyCode::Enter => {
                    if let Some(b) = self.selected_branch() {
                        self.branch = Some(b);
                        self.request_files();
                        self.focus = Focus::Sidebar;
                    }
                    false
                }
                // And space uses it as base, which is the other gesture needed
                // and on the desktop is the field at the top.
                KeyCode::Char(' ') => {
                    if let Some(b) = self.selected_branch() {
                        self.base = b;
                        self.branch = None;
                        self.request_files();
                    }
                    false
                }
                KeyCode::Char('v') => {
                    // Back to the working tree: with no branch, the list is your
                    // uncommitted changes against the base.
                    if let Some(b) = self.selected_branch() {
                        self.branch = if self.branch.as_deref() == Some(b.as_str()) { None } else { Some(b) };
                        self.request_files();
                    }
                    false
                }
                _ => false,
            },
            SidebarTab::Prs => match code {
                KeyCode::Up => { self.prs_selected = self.prs_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    if self.prs_selected + 1 < self.prs.len() { self.prs_selected += 1; }
                    false
                }
                KeyCode::Enter => {
                    let Some(entry) = self.prs.get(self.prs_selected).cloned() else { return false };
                    // Opening a PR sets the review on its branch and its
                    // base, as on the desktop: otherwise you looked at the PR and
                    // the file list was still the old one.
                    //
                    // By its git branch, not by the name the PR carries: that
                    // one is the opener's and doesn't exist in your copy, so
                    // the diff came out without a single file.
                    let field = |key: &str| entry.get(key).and_then(Value::as_str).map(String::from);
                    if let Some(base) = field("baseRefName") {
                        self.base = self.pr_branch(&base);
                    }
                    if let Some(head) = field("headRefName") {
                        self.branch = Some(self.pr_branch(&head));
                        self.request_files();
                    }
                    if let Some(pr) = entry.get("number").and_then(Value::as_u64) {
                        self.request_pr_detail(pr);
                    }
                    false
                }
                _ => false,
            },
        }
    }

    async fn handle_files_key(&mut self, code: KeyCode) -> bool {
        // Navigation is over a single list: the files and, under each open one,
        // the lines of its diff.
        match code {
            // Same path as the wheel: moving drops the drag anchor,
            // otherwise what's in between keeps getting marked.
            KeyCode::Up => { self.select_file_by(-1); false }
            KeyCode::Down => { self.select_file_by(1); false }
            KeyCode::PageUp => { self.select_file_by(-10); false }
            KeyCode::PageDown => { self.select_file_by(10); false }
            KeyCode::Char(' ') => {
                // Over a comment, the same gesture marks it resolved.
                if let Some(id) = self.selected_comment() {
                    self.toggle_resolved(id).await;
                    return false;
                }
                if let Some(path) = self.selected_path() {
                    if !self.reviewed.remove(&path) { self.reviewed.insert(path); }
                    self.save_reviewed();
                }
                false
            }
            KeyCode::Char('f') => {
                self.file_filter = self.next_file_filter();
                self.files_selected = 0;
                // Another filter means other rows: the marked block is no longer
                // the one it was.
                self.drag_anchor = None;
                false
            }
            // Collapse everything at once: with several diffs open, the file
            // list gets lost from view. The desktop has its two buttons
            // to expand and collapse all.
            KeyCode::Char('z') => {
                self.toggle_all_files().await;
                false
            }
            KeyCode::Enter => {
                // Over a comment, Enter replies to it; over a file, it
                // opens its diff.
                if let Some(id) = self.selected_comment() {
                    self.input_purpose = Some(InputPurpose::CommentReply(id));
                    self.input.clear();
                    return false;
                }
                if let Some(path) = self.selected_path() {
                    self.toggle_file(path).await;
                }
                false
            }
            KeyCode::Char('e') if self.selected_comment().is_some() => {
                self.start_comment_edit();
                false
            }
            KeyCode::Char('d') if self.selected_comment().is_some() => {
                self.delete_selected_comment().await;
                false
            }
            _ => false,
        }
    }

    /// Closes every open diff, or opens those of the visible files
    /// if none was open.
    async fn toggle_all_files(&mut self) {
        if !self.expanded.is_empty() {
            self.expanded.clear();
            self.files_selected = 0;
            return;
        }
        // Each file is a request to the daemon, so there's a cap: with sixteen
        // hundred, this sat for twenty seconds requesting diffs that don't
        // fit on screen and won't be read in one sitting.
        const AT_MOST: usize = 100;
        let all = super::format::paths(self.visible_files());
        let total = all.len();
        for path in all.into_iter().take(AT_MOST) {
            self.toggle_file(path).await;
        }
        self.status = match total > AT_MOST {
            true => tf("abiertos {open} de {total}: los demás, uno a uno con Enter", &[("open", &AT_MOST), ("total", &total)]),
            false => String::new(),
        };
    }

    /// Opens a file's diff under its row, or closes it if already open.
    /// The desktop lets several be open at once; that's why it's a map and
    /// not a "current" file.
    pub(super) async fn toggle_file(&mut self, path: String) {
        // Expanding or closing moves every row, so a marked block is
        // no longer the one it was: a selection from another file
        // was left, with its numbers, over the one you just opened.
        self.drag_anchor = None;
        if self.expanded.remove(&path).is_some() {
            return;
        }
        let mut body = json!({
            "id": "1", "cmd": "review.file", "cwd": self.cwd, "base": self.base, "path": path,
        });
        // With a branch picked, the diff is its own; without it, the working
        // tree's. Without sending it the latter was opened.
        if let Some(branch) = &self.branch {
            body["branch"] = json!(branch);
        }
        let data = crate::request_data(body).await;
        let diff = data.ok().and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| t("(no se pudo cargar el diff)").to_string());
        self.expanded.insert(path, diff);
    }

    async fn handle_text_input(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char(c) => self.input.push(c),
            KeyCode::Backspace => { self.input.pop(); }
            KeyCode::Esc => {
                self.input_purpose = None;
                self.input.clear();
            }
            KeyCode::Enter => {
                match self.input_purpose.take() {
                    Some(InputPurpose::Ask) => {
                        if !self.input.trim().is_empty() { self.start_ask(); }
                    }
                    Some(InputPurpose::PrComment) => self.submit_pr_comment().await,
                    Some(InputPurpose::FileComment) => self.submit_file_comment().await,
                    Some(InputPurpose::InlineComment(line)) => self.submit_inline_comment(line).await,
                    Some(InputPurpose::CommentReply(id)) => self.submit_comment_reply(id).await,
                    Some(InputPurpose::CommentEdit(id)) => self.submit_comment_edit(id).await,
                    Some(InputPurpose::PrReview(event)) => self.submit_pr_review(event).await,
                    Some(InputPurpose::Context) => self.context = std::mem::take(&mut self.input),
                    Some(InputPurpose::Search) => {
                        self.search = std::mem::take(&mut self.input);
                        self.branches_selected = 0;
                    }
                    Some(InputPurpose::FileSearch) => {
                        self.file_search = std::mem::take(&mut self.input);
                        self.files_selected = 0;
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

}

impl ReviewState {
    /// Opens the drawer's ask box, the drawer with it if it was folded.
    pub(super) fn start_asking(&mut self) {
        self.input_purpose = Some(InputPurpose::Ask);
        self.input.clear();
        self.open_drawer();
    }

    pub(super) fn start_pr_comment(&mut self) {
        self.input_purpose = Some(InputPurpose::PrComment);
        self.input.clear();
    }

    /// Switches to the repo at `cwd` and loads it whole, with its own base:
    /// `enter` only loads once, so the old project's files and rail stayed.
    pub(super) fn open_project(&mut self, cwd: String) {
        self.base = bento_review::branches::review_base(&cwd);
        (self.cwd, self.branch, self.entered) = (cwd, None, true);
        self.files.clear();
        self.request_files();
        self.request_sidebar_tab(SidebarTab::Branches);
    }
}
