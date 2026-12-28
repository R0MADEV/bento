//! A PR that was reviewed opens on its review: the newest one saved for the
//! PR's branch (as `bento_review::checkpoints` matches branches) takes the
//! drawer, and `P` swaps it with the PR's description. It used to open on the
//! description, and the review was left to find in the history.

use serde_json::{json, Value};

use crossterm::event::KeyCode;

use super::{Fetched, InputPurpose, ReviewState};
use crate::i18n::{n_, t};

impl ReviewState {
    /// A PR just opened: its review, if it was reviewed. Asked now and not
    /// with its detail, or it would land before the PR is open and be dropped.
    pub(super) fn look_for_pr_review(&mut self, pr: u64) {
        if let Some(branch) = self.branch.clone() {
            self.request_pr_review(pr, branch);
        }
    }

    /// Looks for the PR's review off the loop; it lands through `Fetched`.
    pub(super) fn request_pr_review(&mut self, pr: u64, branch: String) {
        self.begin_request();
        let (tx, cwd) = (self.work_tx.clone(), self.cwd.clone());
        tokio::spawn(async move {
            let found = find(&cwd, &branch).await;
            let _ = tx.send(Fetched::PrReview { pr, found });
        });
    }

    /// The review found for `pr`, if it is still the PR open and no review
    /// is running: a late answer must not cover what is on screen now.
    pub(super) fn pr_review_arrived(&mut self, pr: u64, found: Option<(Value, bool)>) {
        let is_still_open = self.current_pr == Some(pr);
        let Some((checkpoint, stale)) = found.filter(|_| is_still_open && !self.running) else { return };
        self.show_checkpoint(&checkpoint, stale);
        self.open_drawer();
    }

    /// What the drawer's foot says, `P` included once there is a review and a
    /// PR to swap between.
    pub(super) fn drawer_hint(&self) -> &'static str {
        if matches!(self.input_purpose, Some(super::InputPurpose::Ask)) {
            return t("Enter enviar · Esc cancelar");
        }
        let has_both = self.current_pr.is_some() && !self.output.is_empty();
        let hint = match (self.running, self.current_pr.is_some() && !self.asks_review(), has_both) {
            (true, _, _) => n_("c parar · w plegar"),
            (false, true, true) => n_("a comentar · y aprobar · X pedir cambios · P review · w plegar"),
            (false, true, false) => n_("a comentar · y aprobar · X pedir cambios · w plegar"),
            (false, false, true) => n_("↑/↓ scroll · a preguntar · P ver PR · w plegar"),
            (false, false, false) => n_("↑/↓ scroll · a preguntar · w plegar"),
        };
        t(hint)
    }

    /// `P`: the PR's description, or back to its review.
    pub(super) fn toggle_pr_view(&mut self) {
        let has_both = self.current_pr.is_some() && !self.output.is_empty();
        if has_both && !self.running {
            self.shows_review = !self.shows_review;
            self.scroll = 0;
        }
    }
}

/// The newest review of `branch` and whether the branch moved on since.
/// Which one that is (through its remote too) is the core's to say.
async fn find(cwd: &str, branch: &str) -> Option<(Value, bool)> {
    let checkpoint = crate::request_data(json!({ "id": "1", "cmd": "review.checkpoint_get", "cwd": cwd, "base": branch })).await.ok()?;
    let stale = checkpoint.get("stale").and_then(Value::as_bool).unwrap_or(false);
    Some((checkpoint, stale))
}

impl ReviewState {
    /// A key on the PRs' rail. Enter opens the PR, and sets the review on
    /// its branch and its base, as on the desktop: otherwise you looked at
    /// the PR and the file list was still the old one.
    pub(super) fn prs_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Up => self.prs_selected = self.prs_selected.saturating_sub(1),
            KeyCode::Down => {
                if self.prs_selected + 1 < self.prs.len() {
                    self.prs_selected += 1;
                }
            }
            KeyCode::Enter => self.open_selected_pr(),
            _ => {}
        }
    }

    fn open_selected_pr(&mut self) {
        let Some(entry) = self.prs.get(self.prs_selected).cloned() else { return };
        // By its git branch, not by the name the PR carries: that one is the
        // opener's and doesn't exist in your copy, so the diff came out
        // without a single file.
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
    }

    pub(super) fn start_pr_comment(&mut self) {
        self.input_purpose = Some(InputPurpose::PrComment);
        self.input.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_pr(pr: u64) -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.pr_detail = "lo del PR".into();
        state.current_pr = Some(pr);
        state
    }

    fn found() -> Option<(Value, bool)> {
        Some((json!({ "content": "el informe", "session_id": "s1", "session_agent": "claude" }), false))
    }

    #[test]
    fn the_pr_s_review_takes_the_drawer_with_its_session() {
        let mut state = with_pr(7);
        state.pr_review_arrived(7, found());
        assert_eq!(state.drawer_body(), "el informe");
        assert_eq!(state.session_id.as_deref(), Some("s1"), "so asking it goes on with that session");
    }

    #[test]
    fn a_late_answer_does_not_cover_what_is_on_screen() {
        let mut moved_on = with_pr(8);
        moved_on.pr_review_arrived(7, found());
        assert_eq!(moved_on.drawer_body(), "lo del PR", "another PR is open now");

        let mut running = with_pr(7);
        running.running = true;
        running.output = "corriendo".into();
        running.pr_review_arrived(7, found());
        assert_eq!(running.output, "corriendo", "a running review is not replaced");

        let mut none = with_pr(7);
        none.pr_review_arrived(7, None);
        assert_eq!(none.drawer_body(), "lo del PR", "never reviewed: the description");
    }

    #[test]
    fn p_swaps_the_review_and_the_description() {
        let mut state = with_pr(7);
        state.pr_review_arrived(7, found());
        state.toggle_pr_view();
        assert_eq!(state.drawer_body(), "lo del PR");
        state.toggle_pr_view();
        assert_eq!(state.drawer_body(), "el informe");
    }

    #[test]
    fn the_drawer_s_foot_says_where_p_goes() {
        let mut state = with_pr(7);
        assert!(!state.drawer_hint().contains('P'), "no review, nothing to swap: {}", state.drawer_hint());
        state.pr_review_arrived(7, found());
        assert!(state.drawer_hint().contains("a preguntar") && state.drawer_hint().contains("P ver PR"), "{}", state.drawer_hint());
        state.toggle_pr_view();
        assert!(state.drawer_hint().contains("a comentar") && state.drawer_hint().contains("P review"), "{}", state.drawer_hint());
        state.toggle_pr_view();
        state.start_asking();
        assert_eq!(state.drawer_hint(), "Enter enviar · Esc cancelar", "typing, how to send it");
    }

    #[tokio::test]
    async fn it_is_looked_for_once_the_pr_has_opened_not_before() {
        // The saved review is on disk and the PR's detail comes from GitHub:
        // asked together, the review landed first, while no PR was open yet,
        // and was dropped. It is asked for when the PR opens.
        let mut state = ReviewState::new("/repo".to_string());
        state.branch = Some("feat/a".into());
        let detail = || Fetched::PrDetail { pr: 7, checks: String::new(), ci: String::new(), inline: String::new(), comments: String::new(), raw: vec![], threads: Value::Null };
        state.apply_fetched(detail());
        assert!(state.loading, "the PR opened: its review is being looked for");

        state.apply_fetched(Fetched::PrReview { pr: 7, found: None });
        state.apply_fetched(detail());
        assert!(!state.loading, "the same PR refreshed (after approving it) is not looked up again");
    }

    #[tokio::test]
    async fn looking_for_it_counts_as_loading_until_it_lands() {
        let mut state = with_pr(7);
        state.request_pr_review(7, "feat/a".into());
        assert!(state.loading);
        state.apply_fetched(Fetched::PrReview { pr: 7, found: None });
        assert!(!state.loading);
    }
}
