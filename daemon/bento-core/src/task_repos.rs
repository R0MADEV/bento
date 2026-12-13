//! The repositories the Tasks panel lists worktrees for. They lived only in
//! the desktop app's browser storage, so the CLI could only ever show the repo
//! it was started in. Here they sit in `~/.bento`, with the rest of what the
//! three clients share.

use std::path::{Path, PathBuf};

fn repos_path() -> Option<PathBuf> {
    Some(crate::home_dir()?.join(".bento").join("task-repos.json"))
}

/// The list in a file. None when it was never written, which is not the same
/// as an empty list: the app moves its old list in only in the first case, so
/// removing the last repo does not bring the old ones back.
pub fn list_in(path: &Path) -> Option<Vec<String>> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Replaces the whole list, as the list keeps repos (no trailing slash, no
/// repeats, nothing blank); says what was kept. Written to a sibling file and
/// renamed over the old one, so a reader never sees half a list.
pub fn save_in(path: &Path, repos: &[String]) -> Result<Vec<String>, String> {
    let mut kept = Vec::new();
    for repo in repos {
        kept = with_added(&kept, repo);
    }
    let raw = serde_json::to_string(&kept).map_err(|e| e.to_string())?;
    crate::atomic::write(path, &raw)?;
    Ok(kept)
}

/// Moves the app's old list in, but only while none was ever written: the
/// check and the write happen with the other clients waiting, so a repo one of
/// them added in between is kept. Says what the list is now.
pub fn move_in_once(path: &Path, old: &[String]) -> Result<Vec<String>, String> {
    let mut now = Vec::new();
    crate::atomic::update(path, |raw| {
        if !raw.trim().is_empty() {
            now = serde_json::from_str(raw).map_err(|e| format!("the projects file cannot be read: {e}"))?;
            return Ok(raw.to_string());
        }
        for repo in old {
            now = with_added(&now, repo);
        }
        serde_json::to_string(&now).map_err(|e| e.to_string())
    })?;
    Ok(now)
}

/// A repo as the list keeps it: no surrounding blanks, no trailing slash.
fn normalized(repo: &str) -> &str {
    repo.trim().trim_end_matches('/')
}

/// `repos` with `repo` at the end, unless it is already there; as the app
/// adds one: no trailing slash, nothing blank.
pub fn with_added(repos: &[String], repo: &str) -> Vec<String> {
    let repo = normalized(repo);
    let is_new = !repo.is_empty() && !repos.iter().any(|known| known == repo);
    let mut repos = repos.to_vec();
    if is_new {
        repos.push(repo.to_string());
    }
    repos
}

/// `repos` without `repo`, however it is written.
pub fn without(repos: &[String], repo: &str) -> Vec<String> {
    let repo = normalized(repo);
    let mut kept = Vec::new();
    for known in repos {
        if known == repo {
            continue;
        }
        kept.push(known.clone());
    }
    kept
}

/// Adds `repo` to the shared list, starting from `otherwise` while the list
/// holds none (the CLI shows its own folder then); says what the list is now.
/// Every client adds through here, so each one's change is kept.
pub fn add_in(path: &Path, repo: &str, otherwise: &[String]) -> Result<Vec<String>, String> {
    change_in(path, otherwise, |repos| with_added(repos, repo))
}

/// Takes `repo` out of the shared list; says what the list is now.
pub fn remove_in(path: &Path, repo: &str) -> Result<Vec<String>, String> {
    change_in(path, &[], |repos| without(repos, repo))
}

/// Changes the list from what is on disk, with the other clients waiting. A
/// file that cannot be read is left alone rather than written over.
fn change_in(path: &Path, otherwise: &[String], change: impl FnOnce(&[String]) -> Vec<String>) -> Result<Vec<String>, String> {
    let mut changed = Vec::new();
    crate::atomic::update(path, |raw| {
        let is_unset = raw.trim().is_empty();
        let stored: Vec<String> = if is_unset { Vec::new() } else { serde_json::from_str(raw).map_err(|e| format!("the projects file cannot be read: {e}"))? };
        let base = if stored.is_empty() { otherwise.to_vec() } else { stored };
        changed = change(&base);
        serde_json::to_string(&changed).map_err(|e| e.to_string())
    })?;
    Ok(changed)
}

/// What a project is called: the last folder of its path, as every client
/// names it.
pub fn project_name(repo: &str) -> &str {
    repo.trim_end_matches('/').rsplit('/').next().unwrap_or(repo)
}

pub fn list() -> Option<Vec<String>> {
    repos_path().and_then(|path| list_in(&path))
}

pub fn move_in(old: &[String]) -> Result<Vec<String>, String> {
    let path = repos_path().ok_or_else(|| "no home dir".to_string())?;
    move_in_once(&path, old)
}

pub fn add(repo: &str, otherwise: &[String]) -> Result<Vec<String>, String> {
    let path = repos_path().ok_or_else(|| "no home dir".to_string())?;
    add_in(&path, repo, otherwise)
}

pub fn remove(repo: &str) -> Result<Vec<String>, String> {
    let path = repos_path().ok_or_else(|| "no home dir".to_string())?;
    remove_in(&path, repo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-task-repos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("task-repos.json")
    }

    #[test]
    fn a_repo_is_added_once_at_the_end_without_its_slash() {
        let repos = vec!["/r/deitu".to_string()];
        assert_eq!(with_added(&repos, "/r/bento/"), vec!["/r/deitu", "/r/bento"]);
        assert_eq!(with_added(&repos, " /r/deitu "), repos, "already there");
        assert_eq!(with_added(&repos, "  "), repos, "nothing to add");
    }

    #[test]
    fn a_project_is_called_by_its_folder() {
        assert_eq!(project_name("/r/bento/"), "bento");
        assert_eq!(project_name("/r/deitu"), "deitu");
        assert_eq!(project_name("solo"), "solo");
    }

    #[test]
    fn a_list_never_written_is_none_not_empty() {
        assert_eq!(list_in(&scratch("missing")), None);
    }

    #[test]
    fn what_is_saved_is_read_back_in_order() {
        let path = scratch("roundtrip");
        let repos = vec!["/r/deitu".to_string(), "/r/ivozprovider".to_string()];
        save_in(&path, &repos).expect("saved");
        assert_eq!(list_in(&path), Some(repos));
    }

    #[test]
    fn an_emptied_list_stays_empty() {
        let path = scratch("emptied");
        save_in(&path, &["/r/a".to_string()]).expect("saved");
        save_in(&path, &[]).expect("saved");
        assert_eq!(list_in(&path), Some(vec![]));
    }

    #[test]
    fn saving_leaves_no_temporary_file_behind() {
        let path = scratch("tidy");
        save_in(&path, &["/r/a".to_string()]).expect("saved");
        let files: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(files, [std::ffi::OsString::from("task-repos.json")]);
    }

    #[test]
    fn a_corrupt_file_reads_as_never_written() {
        let path = scratch("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(list_in(&path), None);
    }

    #[test]
    fn a_repo_is_removed_however_it_is_written() {
        let repos = vec!["/r/deitu".to_string(), "/r/bento".to_string()];
        assert_eq!(without(&repos, " /r/bento/ "), vec!["/r/deitu"]);
        assert_eq!(without(&repos, "/r/other"), repos);
    }

    #[test]
    fn a_saved_list_is_kept_as_the_list_keeps_repos() {
        let path = scratch("cleaned");
        let given = ["/r/a/", "/r/a", " ", "/r/b"].map(String::from);
        assert_eq!(save_in(&path, &given).expect("saved"), vec!["/r/a", "/r/b"]);
    }

    /// The desktop and the CLI add and remove through here: the rule and the
    /// write are the same for both.
    #[test]
    fn adding_and_removing_change_the_shared_list_and_say_what_it_is_now() {
        let path = scratch("add-remove");
        assert_eq!(add_in(&path, "/r/bento/", &[]).expect("added"), vec!["/r/bento"]);
        assert_eq!(add_in(&path, "/r/deitu", &[]).expect("added"), vec!["/r/bento", "/r/deitu"]);
        assert_eq!(remove_in(&path, "/r/bento").expect("removed"), vec!["/r/deitu"]);
        assert_eq!(list_in(&path), Some(vec!["/r/deitu".to_string()]));
    }

    /// The CLI shows its own folder while nothing was ever shared: adding keeps it.
    #[test]
    fn adding_to_a_list_never_written_starts_from_what_was_shown() {
        let path = scratch("add-unset");
        let shown = vec!["/r/cwd".to_string()];
        assert_eq!(add_in(&path, "/r/bento", &shown).expect("added"), vec!["/r/cwd", "/r/bento"]);
    }

    #[test]
    fn repos_added_at_the_same_time_are_all_kept() {
        let path = scratch("race");
        let mut adders = Vec::new();
        for n in 0..8 {
            let path = path.clone();
            adders.push(std::thread::spawn(move || add_in(&path, &format!("/r/{n}"), &[])));
        }
        for adder in adders {
            let added: Result<Vec<String>, String> = adder.join().unwrap();
            added.expect("added");
        }
        assert_eq!(list_in(&path).map(|repos| repos.len()), Some(8));
    }

    /// The app moves its old list in when it finds none; by the time it
    /// writes, another client may have added one, which must stay.
    #[test]
    fn moving_the_old_list_in_leaves_a_list_already_written_alone() {
        let path = scratch("move-late");
        add_in(&path, "/r/added", &[]).expect("added");
        assert_eq!(move_in_once(&path, &["/r/old".to_string()]).expect("moved"), vec!["/r/added"]);
        assert_eq!(list_in(&path), Some(vec!["/r/added".to_string()]));
    }

    #[test]
    fn the_old_list_is_moved_in_when_none_was_written() {
        let path = scratch("move-first");
        let old = vec!["/r/a/".to_string(), "/r/a".to_string()];
        assert_eq!(move_in_once(&path, &old).expect("moved"), vec!["/r/a"]);
        assert_eq!(list_in(&path), Some(vec!["/r/a".to_string()]));
    }
}
