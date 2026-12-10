//! What the author says about the changes, sent with the review. The daemon
//! keeps it per branch (`bento_review::author_context`), so it opens with what
//! was last said about this one, in whatever client.

use serde_json::{json, Value};

use super::{Fetched, ReviewState};

/// Whose context it is: the project and the branch reviewed.
pub(super) type ContextOf = (String, Option<String>);

impl ReviewState {
    fn context_of_now(&self) -> ContextOf {
        (self.cwd.clone(), self.branch.clone())
    }

    /// Asks for this branch's when another one's is on screen.
    pub(super) fn request_context(&mut self) {
        let of = self.context_of_now();
        if self.context_of.as_ref() == Some(&of) {
            return;
        }
        // What was typed and not sent yet goes along; what was kept does not.
        let is_typed = self.context != self.context_kept;
        if !is_typed {
            self.context.clear();
        }
        self.context_kept.clear();
        self.context_known = false;
        self.context_of = Some(of.clone());
        self.begin_request();
        let tx = self.work_tx.clone();
        tokio::spawn(async move {
            let asked = crate::request_data(json!({ "id": "1", "cmd": "review.context", "cwd": of.0, "branch": of.1 })).await;
            let result = match asked {
                Ok(text) => Fetched::Context { of, text: text.as_str().unwrap_or_default().to_string() },
                Err(error) => Fetched::Failed(error.to_string()),
            };
            let _ = tx.send(result);
        });
    }

    /// What was kept, unless something was typed while it came or the branch
    /// on screen is another by now.
    pub(super) fn apply_context(&mut self, of: ContextOf, kept: String) {
        if self.context_of.as_ref() != Some(&of) {
            return;
        }
        self.context_known = true;
        let is_typed = self.context != self.context_kept;
        if !is_typed {
            self.context = kept.clone();
        }
        self.context_kept = kept;
    }

    /// A review ran with it: the daemon has it, it is no longer only typed.
    pub(super) fn context_sent(&mut self) {
        self.context_kept = self.context.clone();
    }

    /// What a run sends: null until this branch's is known, so running before
    /// it lands does not empty what was kept.
    pub(super) fn context_to_send(&self) -> Value {
        let is_known = self.context_known || !self.context.is_empty();
        if !is_known {
            return Value::Null;
        }
        json!(self.context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.branch = Some("feat/a".into());
        state
    }

    fn of(branch: &str) -> ContextOf {
        ("/repo".to_string(), Some(branch.to_string()))
    }

    #[tokio::test]
    async fn a_branch_opens_with_what_was_last_said_about_it() {
        let mut state = state();
        state.request_context();
        assert_eq!(state.context_to_send(), Value::Null, "not known yet");
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "look at x".into() });
        assert_eq!(state.context_to_send(), json!("look at x"));
        assert!(!state.loading);
    }

    #[tokio::test]
    async fn another_branch_does_not_inherit_it() {
        let mut state = state();
        state.request_context();
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "look at x".into() });
        state.branch = Some("feat/b".into());
        state.request_context();
        assert_eq!(state.context, "");
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "late".into() });
        assert_eq!(state.context, "", "an answer for the branch left behind");
    }

    #[tokio::test]
    async fn what_is_typed_meanwhile_stays() {
        let mut state = state();
        state.request_context();
        state.context = "mine".into();
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "kept".into() });
        assert_eq!(state.context_to_send(), json!("mine"));
    }

    /// Writing it and then picking the branch is the usual order.
    #[tokio::test]
    async fn what_was_typed_goes_with_you_to_the_branch_until_it_is_sent() {
        let mut state = state();
        state.request_context();
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "kept".into() });
        state.context = "mine".into();
        state.branch = Some("feat/b".into());
        state.request_context();
        state.apply_fetched(Fetched::Context { of: of("feat/b"), text: "b's".into() });
        assert_eq!(state.context, "mine");

        state.context_sent();
        state.branch = Some("feat/c".into());
        state.request_context();
        assert_eq!(state.context, "", "it was about feat/b");
    }

    #[tokio::test]
    async fn reading_the_files_again_keeps_it() {
        let mut state = state();
        state.request_context();
        state.apply_fetched(Fetched::Context { of: of("feat/a"), text: "kept".into() });
        state.context = "edited".into();
        state.request_context();
        assert_eq!(state.context, "edited");
        assert!(!state.loading, "nothing to ask again");
    }
}
