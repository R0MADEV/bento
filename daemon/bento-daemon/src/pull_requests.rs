//! The pull request of each shared task, asked to GitHub in one place for
//! every client: the task list carries it (`tasks.overview`, `/api/tasks`), so
//! no client has to ask `gh` per task on its own.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use bento_review::ci_turn::{ci_turn, CiTurn};
use bento_review::pr::PrStatus;
use serde_json::json;
use tokio::sync::{broadcast, mpsc};

/// GitHub is asked again this often; a burst of `gh` calls is what rate
/// limits are for, so the tasks are asked one after another.
const ASK_EVERY: Duration = Duration::from_secs(60);

fn known() -> &'static Mutex<HashMap<String, PrStatus>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, PrStatus>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

/// The pull request known for the task at `path`, if it has one.
pub(crate) fn of(path: &str) -> Option<PrStatus> {
    known().lock().ok()?.get(path).cloned()
}

/// What GitHub said for the task at `path` (none: it has no pull request).
/// When its CI just passed or failed, every subscribed client is told.
pub(crate) fn remember(path: &str, pr: Option<PrStatus>) {
    let turn = pr.as_ref().and_then(|pr| turn_of(path, pr));
    if let (Some(turn), Some(pr)) = (turn, pr.as_ref()) {
        tell(path, pr, turn);
    }
    let Ok(mut known) = known().lock() else { return };
    match pr {
        Some(pr) => known.insert(path.to_string(), pr),
        None => known.remove(path),
    };
}

/// What `pr`'s CI did since it was last seen at `path`. Another pull request
/// on the same task is a first look: nothing was seen happen to it.
fn turn_of(path: &str, pr: &PrStatus) -> Option<CiTurn> {
    let known = known().lock().ok()?;
    let before = known.get(path).filter(|before| before.number == pr.number);
    ci_turn(before.map(|before| &before.checks), &pr.checks)
}

fn turns() -> &'static broadcast::Sender<String> {
    static TURNS: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    TURNS.get_or_init(|| broadcast::channel(32).0)
}

fn tell(path: &str, pr: &PrStatus, turn: CiTurn) {
    let event = json!({
        "event": "ci.turned", "path": path, "number": pr.number,
        "title": pr.title, "url": pr.url, "turn": turn,
    });
    let _ = turns().send(event.to_string());
}

/// Sends `out` a `ci.turned` event each time a pull request's CI passes or
/// fails from now on, until the client goes away.
pub(crate) fn subscribe(out: mpsc::UnboundedSender<String>) {
    let mut heard = turns().subscribe();
    tokio::spawn(async move {
        loop {
            let event = match heard.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if out.send(event).is_err() {
                return;
            }
        }
    });
}

/// Asks for every shared task's pull request, now and once a minute.
pub(crate) fn watch() {
    tokio::spawn(async move {
        loop {
            let _ = tokio::task::spawn_blocking(ask_all).await;
            tokio::time::sleep(ASK_EVERY).await;
        }
    });
}

fn followed() -> &'static Mutex<BTreeSet<String>> {
    static FOLLOWED: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    FOLLOWED.get_or_init(Mutex::default)
}

/// A project a client lists although it is not shared (the CLI's own folder):
/// its tasks' pull requests are asked for too.
pub(crate) fn follow(repo: &str) {
    if let Ok(mut followed) = followed().lock() {
        followed.insert(repo.to_string());
    }
}

/// The shared projects and those clients list besides.
fn repos_to_ask() -> BTreeSet<String> {
    let mut repos: BTreeSet<String> = bento_core::task_repos::list().unwrap_or_default().into_iter().collect();
    if let Ok(followed) = followed().lock() {
        repos.extend(followed.iter().cloned());
    }
    repos
}

fn ask_all() {
    for repo in repos_to_ask() {
        for task in bento_review::worktrees::list(&repo) {
            // GitHub out of reach is no answer: what was known stays.
            let Ok(pr) = bento_review::pr::status(&task.path) else { continue };
            remember(&task.path, pr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CLI lists its own folder while nothing is shared: that project's
    /// pull requests are asked for too.
    #[test]
    fn a_project_a_client_lists_is_asked_for_besides_the_shared_ones() {
        follow("/r/only-in-the-cli");
        assert!(repos_to_ask().iter().any(|repo| repo == "/r/only-in-the-cli"));
    }

    fn pr(number: u64, failed: u32, pending: u32) -> PrStatus {
        let mut pr: PrStatus = serde_json::from_value(serde_json::json!({
            "state": "OPEN", "title": "Rebranding", "url": "https://github.test/pr", "number": number
        }))
        .unwrap();
        pr.checks = bento_review::pr::ChecksReport { failed, pending, total: 2, ..Default::default() };
        pr
    }

    #[tokio::test]
    async fn a_client_is_told_when_a_pull_requests_ci_settles() {
        let (out, mut client) = tokio::sync::mpsc::unbounded_channel();
        subscribe(out);
        tokio::task::yield_now().await;

        remember("/r/ci-settles", Some(pr(7, 0, 2)));
        remember("/r/ci-settles", Some(pr(7, 0, 0)));

        let event = tokio::time::timeout(Duration::from_secs(2), client.recv()).await.expect("told in time").expect("an event");
        let event: serde_json::Value = serde_json::from_str(&event).unwrap();
        assert_eq!(
            event,
            serde_json::json!({
                "event": "ci.turned", "path": "/r/ci-settles", "number": 7,
                "title": "Rebranding", "url": "https://github.test/pr", "turn": "passed"
            })
        );
    }

    #[test]
    fn another_pull_request_on_the_same_task_is_a_first_look() {
        remember("/r/new-pr", Some(pr(7, 0, 2)));
        assert_eq!(turn_of("/r/new-pr", &pr(8, 1, 0)), None);
        assert_eq!(turn_of("/r/new-pr", &pr(7, 1, 0)), Some(bento_review::ci_turn::CiTurn::Failed));
    }
}
