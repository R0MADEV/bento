//! Doing something to a pull request — replying, editing or withdrawing a
//! comment, resolving a conversation, commenting, submitting a review — and
//! reading back what it changed. Each goes to GitHub, and awaited on the loop
//! it froze the panel for seconds, with "resolviendo…" never even drawn.

use serde_json::{json, Value};

use super::{Fetched, ReviewState};

/// What is read back once GitHub answered, so the change shows without
/// reopening the PR.
pub(super) enum ReadBack {
    Nothing,
    Comments,
    Threads,
    /// Its checks and conversation, after commenting on it or reviewing it.
    Detail,
}

impl ReviewState {
    /// Sends `req` off the loop. `done` is what to say when it worked,
    /// `failed` words the error.
    pub(super) fn spawn_pr_action(&mut self, pr: u64, req: Value, (done, failed): (String, fn(String) -> String), read_back: ReadBack) {
        self.begin_request();
        let (tx, cwd) = (self.work_tx.clone(), self.cwd.clone());
        tokio::spawn(async move {
            let status = match crate::request_data(req).await {
                Ok(_) => done,
                Err(error) => failed(error.to_string()),
            };
            let ask = |cmd: &str| json!({ "id": "1", "cmd": cmd, "cwd": cwd, "pr": pr });
            let (mut comments, mut threads, mut detail) = (None, None, false);
            match read_back {
                ReadBack::Nothing => {}
                ReadBack::Comments => {
                    let read = crate::request_data(ask("review.pr_review_comments")).await;
                    comments = Some(read.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default());
                }
                ReadBack::Threads => threads = crate::request_data(ask("review.pr_threads")).await.ok(),
                ReadBack::Detail => detail = true,
            }
            let _ = tx.send(Fetched::PrActed { pr, status, comments, threads, detail });
        });
    }

    /// What a PR action came back with, if that PR is still the one open.
    pub(super) fn pr_acted(&mut self, pr: u64, status: String, (comments, threads): (Option<Vec<Value>>, Option<Value>), detail: bool) {
        if self.current_pr != Some(pr) {
            return;
        }
        self.pr_status = status;
        if let Some(comments) = comments {
            self.inline_comments = comments;
        }
        if let Some(threads) = threads {
            self.threads = threads;
        }
        if detail {
            self.request_pr_detail(pr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fetched, ReviewState};
    use serde_json::{json, Value};

    fn on_pr(pr: u64) -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.current_pr = Some(pr);
        state
    }

    #[tokio::test]
    async fn resolving_says_so_at_once_and_answers_when_github_does() {
        let mut state = on_pr(7);
        state.inline_comments = vec![json!({ "id": 3, "path": "a.rs" })];
        state.toggle_resolved(3);
        assert_eq!(state.pr_status, "resolviendo la conversación…");
        assert!(state.loading, "it is out");

        let threads = json!([{ "id": "t", "resolved": true, "comments": [3] }]);
        state.apply_fetched(Fetched::PrActed { pr: 7, status: "conversación resuelta".into(), comments: None, threads: Some(threads.clone()), detail: false });
        assert_eq!((state.pr_status.as_str(), &state.threads), ("conversación resuelta", &threads));
        assert!(!state.loading);
    }

    #[tokio::test]
    async fn the_comments_read_back_show_without_reopening_the_pr() {
        let mut state = on_pr(7);
        state.begin_request();
        let comments = vec![json!({ "id": 9, "path": "a.rs", "body": "fixed" })];
        state.apply_fetched(Fetched::PrActed { pr: 7, status: "comentario corregido".into(), comments: Some(comments.clone()), threads: None, detail: false });
        assert_eq!(state.inline_comments, comments);
        assert_eq!(state.threads, Value::Null, "what was not read back is left alone");
    }

    #[tokio::test]
    async fn an_answer_for_a_pr_left_meanwhile_is_dropped() {
        let mut state = on_pr(8);
        state.pr_status = "viendo el 8".into();
        state.begin_request();
        state.apply_fetched(Fetched::PrActed { pr: 7, status: "comentario borrado".into(), comments: Some(vec![]), threads: None, detail: false });
        assert_eq!(state.pr_status, "viendo el 8");
    }

    #[tokio::test]
    async fn a_comment_on_the_pr_reads_its_detail_again() {
        let mut state = on_pr(7);
        state.begin_request();
        state.apply_fetched(Fetched::PrActed { pr: 7, status: "comentario agregado".into(), comments: None, threads: None, detail: true });
        assert_eq!(state.pr_status, "comentario agregado");
        assert!(state.loading, "its detail is being read");
    }
}
