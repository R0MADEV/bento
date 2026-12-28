//! Where per-project state is filed on disk. One naming scheme for every
//! store under `~/.bento`, so a project+ref pair always lands on the same
//! file no matter who writes it.

use std::path::{Path, PathBuf};

/// Stable FNV-1a 64-bit — no extra dependency for what is just a filename.
pub fn fnv1a(s: &str) -> String {
    let mut h: u64 = 14695981039346656037;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    format!("{:016x}", h)
}

/// `~/.bento/<name>`, the directory a store lives in.
pub fn store_dir(name: &str) -> Option<PathBuf> {
    Some(bento_core::home_dir()?.join(".bento").join(name))
}

/// The file holding the state for `(cwd, reference)` inside `dir`: filed by
/// the folder's place (`place`), so a repo moved or cloned again elsewhere
/// finds its own. A file still filed by the folder's path is moved over.
pub fn entry_path(dir: &Path, cwd: &str, reference: &str) -> PathBuf {
    let key = format!("{}:{reference}", place(cwd));
    let legacy = format!("{cwd}:{reference}");
    moved_in(dir, &key, &legacy, "json")
}

/// The file named by `key` in `dir`. One still named by `legacy`, as it was
/// filed before, is renamed to it first: nobody loses what they had.
pub fn moved_in(dir: &Path, key: &str, legacy: &str, extension: &str) -> PathBuf {
    let path = dir.join(format!("{}.{extension}", fnv1a(key)));
    let old = dir.join(format!("{}.{extension}", fnv1a(legacy)));
    let is_to_move = old != path && !path.exists() && old.exists();
    if is_to_move {
        let _ = std::fs::rename(&old, &path);
    }
    path
}

/// What makes a project the same one on every machine and in every folder:
/// its `origin` (else its first remote) as `host/owner/repo`; with none, its
/// repo's own folder.
pub fn project_identity(folder: &str) -> String {
    let remote = crate::vcs::git_cmd(folder, &["remote", "get-url", "origin"]).ok().or_else(|| {
        let first = crate::vcs::git_cmd(folder, &["remote"]).ok()?.lines().next()?.trim().to_string();
        crate::vcs::git_cmd(folder, &["remote", "get-url", &first]).ok()
    });
    match remote.map(|url| normalize_remote(&url)).filter(|url| !url.is_empty()) {
        Some(url) => url,
        None => crate::project_settings::main_folder(folder).unwrap_or_else(|| folder.trim_end_matches('/').to_string()),
    }
}

/// Where a folder's own state is filed: the repo's checkout by its project
/// (`project_identity`), wherever it is cloned; any other folder — a task's
/// worktree, which lives on one machine and goes away with its task — by itself.
pub fn place(cwd: &str) -> String {
    let Some(main) = crate::project_settings::main_folder(cwd) else { return cwd.to_string() };
    let here = Path::new(cwd).canonicalize().ok();
    let is_checkout = here.as_deref() == Some(Path::new(&main));
    match is_checkout {
        true => project_identity(&main),
        false => cwd.to_string(),
    }
}

/// `git@github.com:Irontec/isbc.git`, `https://user@github.com/irontec/isbc`
/// and `ssh://git@github.com:22/irontec/isbc.git` are all `github.com/irontec/isbc`.
pub fn normalize_remote(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
        None => url.split_once(':').unwrap_or((url, "")),
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let path = path.trim_matches('/');
    if path.is_empty() {
        return host.to_lowercase();
    }
    format!("{host}/{path}").to_lowercase()
}

/// A list saved per project and ref. Anything unreadable or
/// corrupt reads as an empty list: the cost of being wrong is marking
/// again, and a broken file can't bring down the panel.
pub fn read_list(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

/// Replaces it. An empty list deletes the file instead of leaving an orphan.
pub fn write_list(dir: &std::path::Path, path: &std::path::Path, values: &[String]) -> Result<(), String> {
    if values.is_empty() {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string(values).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn clone_of(origin: &Path, name: &str) -> crate::test_support::TestRepo {
        let clone = repo(name);
        run(&clone.0, &["remote", "add", "origin", origin.to_str().unwrap()]);
        clone
    }

    #[test]
    fn two_clones_of_a_project_are_one_place_and_a_task_s_worktree_is_its_own() {
        let first = repo("place-first");
        commit_file(&first.0, "root\n", "root");
        run(&first.0, &["remote", "add", "origin", "git@github.com:Irontec/isbc.git"]);
        let second = clone_of(Path::new("https://github.com/irontec/isbc"), "place-second");
        let first_path = first.0.to_str().unwrap();

        assert_eq!(place(first_path), "github.com/irontec/isbc");
        assert_eq!(place(second.0.to_str().unwrap()), "github.com/irontec/isbc");

        let task = first.0.with_file_name(format!("{}-task", first.0.file_name().unwrap().to_string_lossy()));
        run(&first.0, &["worktree", "add", "-qb", "feat/x", task.to_str().unwrap()]);
        assert_eq!(place(task.to_str().unwrap()), task.to_str().unwrap(), "a task's state stays its own");
        assert_eq!(project_identity(task.to_str().unwrap()), "github.com/irontec/isbc");
        assert_eq!(place("/no/such/folder"), "/no/such/folder");
        let _ = std::fs::remove_dir_all(task);
    }

    #[test]
    fn a_file_filed_by_the_folder_is_moved_to_the_project_and_found_from_another_clone() {
        let first = repo("moved-first");
        run(&first.0, &["remote", "add", "origin", "git@github.com:irontec/aps.git"]);
        let second = clone_of(Path::new("git@github.com:irontec/aps.git"), "moved-second");
        let dir = std::env::temp_dir().join(format!("bento-store-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first_path = first.0.to_str().unwrap();
        let legacy = dir.join(format!("{}.json", fnv1a(&format!("{first_path}:main"))));
        std::fs::write(&legacy, "[\"a.rs\"]").unwrap();

        let path = entry_path(&dir, first_path, "main");
        assert!(!legacy.exists(), "moved, not copied");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[\"a.rs\"]");
        assert_eq!(entry_path(&dir, second.0.to_str().unwrap(), "main"), path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
