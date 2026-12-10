//! The report column: whether it is showing a review or the list of past
//! ones, how wide it is, and where the focus goes. Split out of `mod.rs` for

use serde_json::{json, Value};

use super::{Fetched, Focus, ReviewState};
use crate::i18n::t;

impl ReviewState {
    /// Moves the focus one column right, skipping the drawer when it is not
    /// there — keys landing on something invisible read as a dead keyboard.
    pub(super) fn focus_right(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar => Focus::Files,
            Focus::Files if self.drawer_open => Focus::Drawer,
            other => other,
        };
    }

    /// And one column left.
    pub(super) fn focus_left(&mut self) {
        self.focus = match self.focus {
            Focus::Drawer => Focus::Files,
            Focus::Files => Focus::Sidebar,
            other => other,
        };
    }

    /// Scrolls the report. `saturating_add_signed` on an unsigned counter
    /// already stops at the top, which is what scrolling up past the
    /// beginning should do.
    /// What the drawer shows. There is only one: while a review runs it shows
    /// the review —which is what you are waiting for—, otherwise the open PR.
    /// The PR's diff doesn't go here: that one is read in the file list, which
    /// is already on its branch.
    pub(super) fn drawer_body(&self) -> &str {
        match self.shows_pr() {
            true => &self.pr_detail,
            false => &self.output,
        }
    }

    /// The open PR, unless a review was run or opened after it: the drawer
    /// keeps the last thing asked for, and a finished review is not undone.
    fn shows_pr(&self) -> bool {
        !self.running && !self.shows_review && !self.pr_detail.is_empty()
    }

    /// Whether the drawer shows a finished review to ask about.
    pub(super) fn asks_review(&self) -> bool {
        !self.shows_pr() && !self.running && !self.output.is_empty()
    }

    pub(super) fn drawer_title(&self) -> String {
        if self.shows_pr() {
            if let Some(pr) = self.current_pr {
                return format!("PR #{pr}");
            }
        }
        if !self.running {
            return "REVIEW".to_string();
        }
        match self.last_progress.is_empty() {
            true => t("REVIEW · corriendo…").to_string(),
            false => format!("REVIEW · {}", self.last_progress),
        }
    }

    pub(super) fn scroll_drawer(&mut self, delta: i16) {
        // Up to its end, which the last draw measured; reaching it follows
        // what is added, as a chat does.
        let max = self.drawer_max.get();
        let next = self.scroll.min(max).saturating_add_signed(delta).min(max);
        self.scroll = if next >= max { crate::tui::drawer::FOLLOW } else { next };
    }

    /// Opens the review selected in the history: its report and, with it, the
    /// verifier's session — which is what makes "keep asking about this one"
    /// work later.
    pub(super) async fn open_selected_review(&mut self) {
        let Some(entry) = self.checkpoints.get(self.checkpoints_selected).cloned() else { return };
        let base = entry.get("base").and_then(Value::as_str).unwrap_or(&self.base).to_string();
        let mut body = json!({ "id": "1", "cmd": "review.checkpoint_get", "cwd": self.cwd, "base": base });
        // Asking for this run rather than the newest of that branch, which is
        // the whole point of keeping them apart.
        if let Some(run) = entry.get("run_id").and_then(Value::as_str) {
            body["run_id"] = json!(run);
        }
        let Ok(cp) = crate::request_data(body).await else {
            self.status = t("no se pudo abrir esa review").into();
            return;
        };
        let stale = entry.get("stale").and_then(Value::as_bool).unwrap_or(false);
        self.show_checkpoint(&cp, stale);
    }

    /// A saved review in the drawer, with the verifier's session so asking it
    /// goes on where it left off.
    pub(super) fn show_checkpoint(&mut self, cp: &Value, stale: bool) {
        self.output = cp.get("content").and_then(Value::as_str).unwrap_or_default().to_string();
        self.session_id = cp.get("session_id").and_then(Value::as_str).map(String::from);
        self.session_agent = cp.get("session_agent").and_then(Value::as_str).map(String::from);
        // Its run, so a question about it reaches it and resumes its session.
        self.run_id = cp.get("run_id").and_then(Value::as_str).map(String::from);
        let base = cp.get("base").and_then(Value::as_str).map_or_else(|| self.base.clone(), String::from);
        self.filed = Some((base, cp.get("branch").and_then(Value::as_str).map(String::from)));
        // A conversation is read from its last answer, a report from its top.
        let has_conversation = bento_review::checkpoints::has_conversation(&self.output);
        self.scroll = if has_conversation { crate::tui::drawer::FOLLOW } else { 0 };
        self.running = false;
        self.shows_review = true;
        self.last_progress.clear();
        self.showing_history = false;
        // The listing already says which ones the branch left behind; when opening
        // one, it says so again, since that's when the report is going to be read.
        self.status = match stale {
            true => t("esta review es de un commit que la rama ya dejó atrás").into(),
            false => String::new(),
        };
    }

    /// Deletes the review selected in the history and asks for the list
    /// again. Naming the run is what makes the delete reach the file; by base
    /// alone it missed and the entry came back on the next listing.
    pub(super) async fn delete_selected_review(&mut self) {
        let Some(entry) = self.checkpoints.get(self.checkpoints_selected).cloned() else { return };
        let Some(base) = entry.get("base").and_then(Value::as_str).map(String::from) else { return };
        let run = entry.get("run_id").and_then(Value::as_str).map(String::from);
        let body = json!({
            "id": "1", "cmd": "review.checkpoint_delete",
            "cwd": self.cwd, "base": base, "run_id": run,
        });
        if crate::request_data(body).await.is_err() {
            self.status = t("no se pudo borrar esa review").into();
            return;
        }
        self.checkpoints.remove(self.checkpoints_selected);
        if self.checkpoints_selected >= self.checkpoints.len() {
            self.checkpoints_selected = self.checkpoints.len().saturating_sub(1);
        }
    }

    /// Swaps the drawer between the report and the list of past reviews,
    /// asking for the list off the loop when it is opened.
    pub(super) fn toggle_history(&mut self) {
        self.showing_history = !self.showing_history;
        self.drawer_open = true;
        if self.drawer_width <= crate::tui::drawer::COLLAPSED_WIDTH {
            self.drawer_width = self.restored_drawer_width;
        }
        if self.showing_history {
            let body = json!({ "id": "1", "cmd": "review.checkpoints", "cwd": self.cwd });
            self.spawn_list_request(body, Fetched::Checkpoints);
        }
    }

    /// Moves the report's edge with the keyboard, with the same limits as the
    /// mouse: it is the only way to change it without a mouse.
    pub(in crate::tui) fn nudge_drawer(&mut self, delta: i16, total: u16) {
        let moved = i32::from(self.drawer_width) + i32::from(delta);
        let column = u16::try_from(i32::from(total) - moved.max(0)).unwrap_or(0);
        self.drawer_width = crate::tui::drawer::width_after_drag(column, total);
        self.drawer_open = true;
    }

    /// Whether a text box is open (context, question, search). While one is,
    /// the keys are its own: panel shortcuts that look at them first —size
    /// mode— have to step aside, or an "s" could not be typed.
    pub(in crate::tui) fn is_typing(&self) -> bool {
        self.input_purpose.is_some()
    }

    /// Shows the drawer, so a report never lands somewhere invisible.
    pub(super) fn open_drawer(&mut self) {
        self.drawer_open = true;
        // A report takes the drawer back from the list: you asked for this one.
        self.showing_history = false;
        if self.drawer_width <= crate::tui::drawer::COLLAPSED_WIDTH {
            self.drawer_width = self.restored_drawer_width;
        }
    }

    /// Folds it to its stub, or brings it back to the width it had. Folding
    /// leaves the stub rather than hiding it, so there is something to click.
    pub(in crate::tui) fn toggle_drawer(&mut self) {
        if !self.drawer_open {
            self.open_drawer();
            return;
        }
        self.drawer_width = crate::tui::drawer::toggle(self.drawer_width, &mut self.restored_drawer_width);
    }
}
