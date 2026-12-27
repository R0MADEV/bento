//! The pull request of each shared task, asked to GitHub in one place for
//! every client: the task list carries it (`tasks.overview`, `/api/tasks`), so
//! no client has to ask `gh` per task on its own.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use bento_review::ci_turn::{self, CiTurned};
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
/// When its CI just passed or failed (`bento_review::ci_turn`), every
/// subscribed client is told.
pub(crate) fn remember(path: &str, pr: Option<PrStatus>) {
    let Ok(mut known) = known().lock() else { return };
    let turned = pr.as_ref().and_then(|pr| ci_turn::turned(path, known.get(path), pr));
    match pr {
        Some(pr) => known.insert(path.to_string(), pr),
        None => known.remove(path),
    };
    drop(known);
    if let Some(turned) = turned {
        tell(&turned);
    }
}

fn turns() -> &'static broadcast::Sender<String> {
    static TURNS: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    TURNS.get_or_init(|| broadcast::channel(32).0)
}

fn tell(turned: &CiTurned) {
    let Ok(mut event) = serde_json::to_value(turned) else { return };
    event["event"] = json!("ci.turned");
    let _ = turns().send(event.to_string());
}

/// Sends `out` a `ci.turned` event each time a pull request's CI passes or
/// fails from now on, until the client goes away.
pub(crate) fn subscribe(out: mpsc::UnboundedSender<String>) -> tokio::task::JoinHandle<()> {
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
    })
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

/// One `gh pr list` per project, matched to its tasks by branch: asking
/// `gh pr view` per task was about a thousand calls an hour for a few projects.
fn ask_all() {
    for repo in repos_to_ask() {
        // GitHub out of reach is no answer: what was known stays.
        let Ok(listed) = bento_review::pr_list::of_repo(&repo) else { continue };
        let mut tasks = Vec::new();
        for task in bento_review::worktrees::list(&repo) {
            tasks.push((task.path, task.branch));
        }
        settle(&tasks, &listed, bento_review::pr::status);
    }
}

/// What each task's pull request is, from the project's list. A task whose
/// pull request the list no longer shows (older than the newest it reaches)
/// is asked on its own with `ask_one`; one without a branch has none.
fn settle(tasks: &[(String, Option<String>)], listed: &HashMap<String, PrStatus>, ask_one: impl Fn(&str) -> Result<Option<PrStatus>, String>) {
    for (path, branch) in tasks {
        let Some(branch) = branch else {
            remember(path, None);
            continue;
        };
        if let Some(pr) = listed.get(branch) {
            remember(path, Some(pr.clone()));
            continue;
        }
        let had_one = of(path).is_some();
        if !had_one {
            remember(path, None);
            continue;
        }
        let Ok(pr) = ask_one(path) else { continue };
        remember(path, pr);
    }
}

/// Asks again for the pull request of the task at `path` right away, on its
/// own thread: after a push or when a client asks for it, the badge shouldn't
/// wait for the next round.
pub(crate) fn refresh(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || {
        if let Ok(pr) = bento_review::pr::status(&path) {
            remember(&path, pr);
        }
    });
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

    /// One list per project now; a task is asked on its own only when it had
    /// a pull request the list no longer shows (one older than it reaches).
    #[test]
    fn the_list_answers_every_task_and_only_a_lost_one_is_asked_alone() {
        let listed = HashMap::from([("feat/listed".to_string(), pr(3, 0, 0))]);
        remember("/r/lost", Some(pr(1, 0, 0)));
        remember("/r/none", None);
        let asked = std::sync::Mutex::new(Vec::new());
        let tasks = vec![
            ("/r/listed".to_string(), Some("feat/listed".to_string())),
            ("/r/none".to_string(), Some("feat/no-pr".to_string())),
            ("/r/lost".to_string(), Some("feat/old".to_string())),
            ("/r/detached".to_string(), None),
        ];

        settle(&tasks, &listed, |path| {
            asked.lock().unwrap().push(path.to_string());
            Ok(Some(pr(1, 0, 0)))
        });

        assert_eq!(asked.into_inner().unwrap(), ["/r/lost"]);
        assert_eq!(of("/r/listed").map(|pr| pr.number), Some(3));
        assert!(of("/r/none").is_none());
        assert_eq!(of("/r/lost").map(|pr| pr.number), Some(1));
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
}
