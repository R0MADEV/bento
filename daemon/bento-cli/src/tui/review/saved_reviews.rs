//! Opening and deleting a review kept in the history. Both waited for the
//! daemon with the loop stopped; they are asked for off it now and land as
//! `Fetched::SavedReview` and `Fetched::SavedReviewGone`.

use serde_json::{json, Value};

use super::{Fetched, ReviewState};
use crate::i18n::t;

impl ReviewState {
    /// Opens the review selected in the history: its report and, with it, the
    /// verifier's session — which is what makes "keep asking about this one"
    /// work later.
    pub(super) fn open_selected_review(&mut self) {
        let Some(entry) = self.checkpoints.get(self.checkpoints_selected).cloned() else { return };
        let base = entry.get("base").and_then(Value::as_str).unwrap_or(&self.base).to_string();
        let mut body = json!({ "id": "1", "cmd": "review.checkpoint_get", "cwd": self.cwd, "base": base });
        // Asking for this run rather than the newest of that branch, which is
        // the whole point of keeping them apart.
        if let Some(run) = entry.get("run_id").and_then(Value::as_str) {
            body["run_id"] = json!(run);
        }
        let stale = entry.get("stale").and_then(Value::as_bool).unwrap_or(false);
        self.begin_request();
        let tx = self.work_tx.clone();
        tokio::spawn(async move {
            let opened = crate::request_data(body).await.ok().map(|cp| (cp, stale));
            let _ = tx.send(Fetched::SavedReview { opened });
        });
    }

    pub(super) fn saved_review_arrived(&mut self, opened: Option<(Value, bool)>) {
        match opened {
            Some((cp, stale)) => self.show_checkpoint(&cp, stale),
            None => self.status = t("no se pudo abrir esa review").into(),
        }
    }

    /// Deletes the review selected in the history. Naming the run is what
    /// makes the delete reach the file; by base alone it missed and the entry
    /// came back on the next listing.
    pub(super) fn delete_selected_review(&mut self) {
        let Some(entry) = self.checkpoints.get(self.checkpoints_selected).cloned() else { return };
        let Some(base) = entry.get("base").and_then(Value::as_str).map(String::from) else { return };
        let run = entry.get("run_id").and_then(Value::as_str).map(String::from);
        let body = json!({
            "id": "1", "cmd": "review.checkpoint_delete",
            "cwd": self.cwd, "base": base, "run_id": run,
        });
        self.begin_request();
        let tx = self.work_tx.clone();
        tokio::spawn(async move {
            let gone = crate::request_data(body).await.is_ok();
            let _ = tx.send(Fetched::SavedReviewGone { base, run, gone });
        });
    }

    /// The delete answered: the entry leaves the list, found by its base and
    /// run, since the selection may have moved meanwhile.
    pub(super) fn saved_review_gone(&mut self, base: &str, run: Option<&str>, gone: bool) {
        if !gone {
            self.status = t("no se pudo borrar esa review").into();
            return;
        }
        let mut found = None;
        for (index, entry) in self.checkpoints.iter().enumerate() {
            let is_base = entry.get("base").and_then(Value::as_str) == Some(base);
            let is_run = entry.get("run_id").and_then(Value::as_str) == run;
            if is_base && is_run {
                found = Some(index);
                break;
            }
        }
        let Some(index) = found else { return };
        self.checkpoints.remove(index);
        if self.checkpoints_selected >= self.checkpoints.len() {
            self.checkpoints_selected = self.checkpoints.len().saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fetched, ReviewState};
    use serde_json::json;

    fn listing() -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.checkpoints = vec![
            json!({ "base": "main", "run_id": "r1" }),
            json!({ "base": "main", "run_id": "r2" }),
        ];
        state
    }

    #[tokio::test]
    async fn a_saved_review_opens_when_it_arrives() {
        let mut state = listing();
        state.begin_request();
        let cp = json!({ "content": "# Informe", "base": "main", "run_id": "r2" });
        state.apply_fetched(Fetched::SavedReview { opened: Some((cp, false)) });
        assert_eq!((state.output.as_str(), state.run_id.as_deref()), ("# Informe", Some("r2")));
    }

    #[tokio::test]
    async fn one_that_could_not_be_opened_says_so() {
        let mut state = listing();
        state.begin_request();
        state.apply_fetched(Fetched::SavedReview { opened: None });
        assert_eq!(state.status, "no se pudo abrir esa review");
    }

    #[tokio::test]
    async fn the_deleted_one_leaves_the_list_even_if_the_selection_moved_meanwhile() {
        let mut state = listing();
        state.checkpoints_selected = 1;
        state.begin_request();
        state.checkpoints_selected = 0;
        state.apply_fetched(Fetched::SavedReviewGone { base: "main".into(), run: Some("r2".into()), gone: true });
        assert_eq!(state.checkpoints, vec![json!({ "base": "main", "run_id": "r1" })]);
    }

    #[tokio::test]
    async fn one_that_could_not_be_deleted_stays() {
        let mut state = listing();
        state.begin_request();
        state.apply_fetched(Fetched::SavedReviewGone { base: "main".into(), run: Some("r2".into()), gone: false });
        assert_eq!((state.checkpoints.len(), state.status.as_str()), (2, "no se pudo borrar esa review"));
    }
}
