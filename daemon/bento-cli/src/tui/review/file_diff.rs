//! A file's diff opened under its row. It was fetched with the loop waiting,
//! so opening a big file froze the panel until the daemon answered; it opens
//! now saying it is loading, and the diff takes its place when it arrives.

use serde_json::json;

use super::{Fetched, ReviewState};
use crate::i18n::t;

/// The comparison a diff belongs to: its base and its branch.
pub(super) type DiffOf = (String, Option<String>);

/// Asks the daemon for `path`'s diff in that comparison.
async fn fetch(cwd: String, (base, branch): DiffOf, path: String) -> String {
    let mut body = json!({ "id": "1", "cmd": "review.file", "cwd": cwd, "base": base, "path": path });
    // With a branch picked, the diff is its own; without it, the working
    // tree's. Without sending it the latter was opened.
    if let Some(branch) = branch {
        body["branch"] = json!(branch);
    }
    let data = crate::request_data(body).await;
    data.ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| t("(no se pudo cargar el diff)").to_string())
}

impl ReviewState {
    fn diff_of_now(&self) -> DiffOf {
        (self.base.clone(), self.branch.clone())
    }

    /// Opens a file's diff under its row, or closes it if already open.
    /// The desktop lets several be open at once; that's why it's a map and
    /// not a "current" file.
    pub(super) fn toggle_file(&mut self, path: String) {
        // Expanding or closing moves every row, so a marked block is
        // no longer the one it was: a selection from another file
        // was left, with its numbers, over the one you just opened.
        self.drag_anchor = None;
        if self.expanded.remove(&path).is_some() {
            return;
        }
        self.expanded.insert(path.clone(), t("Cargando…").to_string());
        self.begin_request();
        let (tx, cwd, of) = (self.work_tx.clone(), self.cwd.clone(), self.diff_of_now());
        tokio::spawn(async move {
            let diff = fetch(cwd, of.clone(), path.clone()).await;
            let _ = tx.send(Fetched::FileDiff { path, of, diff });
        });
    }

    /// Opens a file's diff and waits for it: jumping to a comment needs its
    /// rows to know where the comments are.
    pub(super) async fn open_file_now(&mut self, path: String) {
        self.drag_anchor = None;
        let diff = fetch(self.cwd.clone(), self.diff_of_now(), path.clone()).await;
        self.expanded.insert(path, diff);
    }

    /// A diff came in: shown if its file is still open waiting for it, in
    /// the comparison it was asked for.
    pub(super) fn diff_arrived(&mut self, path: String, of: DiffOf, diff: String) {
        let is_same_comparison = of == self.diff_of_now();
        let is_waiting = self.expanded.get(&path).is_some_and(|shown| shown == t("Cargando…"));
        if !(is_same_comparison && is_waiting) {
            return;
        }
        self.expanded.insert(path, diff);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fetched, ReviewState};
    use crate::i18n::t;

    fn state() -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.branch = Some("feat/a".into());
        state
    }

    fn arrived(state: &mut ReviewState, path: &str, branch: &str, diff: &str) {
        let of = ("main".to_string(), Some(branch.to_string()));
        state.apply_fetched(Fetched::FileDiff { path: path.into(), of, diff: diff.into() });
    }

    #[tokio::test]
    async fn a_file_opens_at_once_and_its_diff_comes_after() {
        let mut state = state();
        state.base = "main".into();
        state.toggle_file("a.rs".into());
        assert_eq!(state.expanded.get("a.rs").map(String::as_str), Some(t("Cargando…")));
        assert!(state.loading);
        arrived(&mut state, "a.rs", "feat/a", "@@ -1 +1 @@\n-a\n+b");
        assert_eq!(state.expanded.get("a.rs").map(String::as_str), Some("@@ -1 +1 @@\n-a\n+b"));
        assert!(!state.loading);
    }

    #[tokio::test]
    async fn a_diff_for_a_file_closed_meanwhile_does_not_open_it_again() {
        let mut state = state();
        state.base = "main".into();
        state.toggle_file("a.rs".into());
        state.toggle_file("a.rs".into());
        arrived(&mut state, "a.rs", "feat/a", "late");
        assert!(!state.expanded.contains_key("a.rs"));
    }

    #[tokio::test]
    async fn a_diff_of_another_comparison_is_not_shown_under_this_one() {
        let mut state = state();
        state.base = "main".into();
        state.toggle_file("a.rs".into());
        arrived(&mut state, "a.rs", "feat/b", "the other branch's");
        assert_eq!(state.expanded.get("a.rs").map(String::as_str), Some(t("Cargando…")));
    }
}
