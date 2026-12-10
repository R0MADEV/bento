//! The pull request of each shared task, asked to GitHub in one place for
//! every client: the task list carries it (`tasks.overview`, `/api/tasks`), so
//! no client has to ask `gh` per task on its own.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use bento_review::pr::PrStatus;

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
pub(crate) fn remember(path: &str, pr: Option<PrStatus>) {
    let Ok(mut known) = known().lock() else { return };
    match pr {
        Some(pr) => known.insert(path.to_string(), pr),
        None => known.remove(path),
    };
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
    let paths = repos_to_ask().into_iter().flat_map(|repo| bento_review::worktrees::list(&repo)).map(|task| task.path);
    for path in paths {
        // GitHub out of reach is no answer: what was known stays.
        let Ok(pr) = bento_review::pr::status(&path) else { continue };
        remember(&path, pr);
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
}
