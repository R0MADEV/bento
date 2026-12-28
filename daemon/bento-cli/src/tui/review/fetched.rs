//! What reaches the Review tab from off the event loop: a chunk of a
//! running review, a request's answer, the daemon's reviews as they change,
//! or its terminal writing. Split out of `mod.rs`.

use serde_json::Value;

use super::ReviewState;
use crate::i18n::t;
use crate::review_stream::ReviewEvent;

/// `select!` needs a future to poll even with no review running;
/// `pending()` never resolves, so that arm simply stays disabled.
async fn recv_optional<T>(rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// What a background request came back with. Requests used to be awaited on
/// the event loop, which stopped the redraw and the keys for as long as the
/// daemon took — and `review.prs` shells out to `gh`, which can take a while.
/// Deciding what to ask is synchronous; asking happens off the loop and lands
/// back here.
/// Something the panel has to react to that did not come from the keyboard.
pub(in crate::tui) enum ReviewUpdate {
    Stream(ReviewEvent),
    Work(Fetched),
    /// The review's terminal wrote something: only a redraw.
    Terminal,
}

pub(in crate::tui) enum Fetched {
    Files { files: Vec<Value>, viewed: Vec<String> },
    /// What was last said about a branch before reviewing it.
    Context { of: super::context::ContextOf, text: String },
    Branches(Vec<String>),
    Prs(Vec<Value>),
    Checkpoints(Vec<Value>),
    /// The daemon's overview of its reviews (`groups` and `summary`), each
    /// time they change. Not a request: it does not count towards what is
    /// loading.
    Runs(Value),
    /// Where a review was opened in terminals, or why not.
    Launched(Result<super::runs::ReviewTerminal, String>),
    /// What a PR brings besides its diff, fetched off the loop (three `gh` calls).
    PrDetail {
        pr: u64,
        checks: String,
        /// How CI goes in a word, from the core's report of the checks.
        ci: String,
        inline: String,
        comments: String,
        raw: Vec<Value>,
        threads: Value,
    },
    /// The PR's saved review and whether its branch moved on, if it has one.
    PrReview { pr: u64, found: Option<(Value, bool)> },
    /// What a PR action came back with, and what it changed, read back.
    PrActed { pr: u64, status: String, comments: Option<Vec<Value>>, threads: Option<Value>, detail: bool },
    /// A review from the history, opened, with whether its branch moved on.
    SavedReview { opened: Option<(Value, bool)> },
    /// A review deleted from the history, or not.
    SavedReviewGone { base: String, run: Option<String>, gone: bool },
    /// A file's diff, for the comparison it was asked in.
    FileDiff { path: String, of: super::file_diff::DiffOf, diff: String },
    /// The daemon said no: shown, not drawn as an empty list ("there is nothing").
    Failed(String),
}

impl ReviewState {
    /// Whatever arrives first: a chunk of a running review, or the result of
    /// a request made off the event loop. One method rather than two
    /// receivers, because `select!` in the panel's loop cannot borrow the
    /// state twice while it also has to draw it.
    pub(in crate::tui) async fn next_update(&mut self) -> Option<ReviewUpdate> {
        let Self { stream_rx, work_rx, dock, .. } = self;
        tokio::select! {
            event = recv_optional(stream_rx) => event.map(ReviewUpdate::Stream),
            fetched = work_rx.recv() => fetched.map(ReviewUpdate::Work),
            _ = dock.changed() => Some(ReviewUpdate::Terminal),
        }
    }


    /// Records that a request went out. The indicator counts them, so two
    /// overlapping requests do not have the first one to land clear it.
    pub(super) fn begin_request(&mut self) {
        self.in_flight += 1;
        self.loading = true;
    }

    /// Applies a result that came back from off the loop.
    pub(super) fn apply_fetched(&mut self, fetched: Fetched) {
        let is_answer = !matches!(fetched, Fetched::Runs(_) | Fetched::Launched(_));
        if is_answer {
            self.in_flight = self.in_flight.saturating_sub(1);
            self.loading = self.in_flight > 0;
        }
        match fetched {
            Fetched::Runs(list) => self.apply_runs(list),
            Fetched::Launched(launched) => self.launched(launched),
            Fetched::Files { files, viewed } => {
                self.files = files;
                self.files_selected = 0;
                self.reviewed = viewed.into_iter().collect();
                self.status.clear();
            }
            Fetched::Context { of, text } => self.apply_context(of, text),
            Fetched::Branches(branches) => { self.branches = branches; self.branches_selected = 0; self.status.clear() }
            Fetched::Prs(prs) => { self.prs = prs; self.prs_selected = 0; self.status.clear() }
            Fetched::Checkpoints(checkpoints) => {
                self.checkpoints = checkpoints;
                self.checkpoints_selected = 0;
                self.status.clear()
            }
            Fetched::PrDetail { pr, checks, ci, inline, comments, raw, threads } => {
                self.threads = threads;
                // What just happened is only cleared when opening another PR:
                // approving refreshes when done, and when the response arrived the
                // error cleared itself, so it looked like it did nothing.
                let same = self.current_pr == Some(pr);
                let header = self.pr_header(pr);
                self.pr_detail = format!("{header}{checks}{inline}\n## {}\n\n{comments}", t("Comentarios"));
                self.pr_summary = self.pr_strip(pr, &ci);
                self.inline_comments = raw;
                self.current_pr = Some(pr);
                self.scroll = 0;
                if !same {
                    self.pr_status.clear();
                    self.look_for_pr_review(pr);
                }
            }
            Fetched::PrReview { pr, found } => self.pr_review_arrived(pr, found),
            Fetched::PrActed { pr, status, comments, threads, detail } => self.pr_acted(pr, status, (comments, threads), detail),
            Fetched::FileDiff { path, of, diff } => self.diff_arrived(path, of, diff),
            Fetched::SavedReview { opened } => self.saved_review_arrived(opened),
            Fetched::SavedReviewGone { base, run, gone } => self.saved_review_gone(&base, run.as_deref(), gone),
            Fetched::Failed(message) => self.status = format!("error: {message}"),
        }
    }
}
