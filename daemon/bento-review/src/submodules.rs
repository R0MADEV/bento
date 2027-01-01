//! A new worktree's git submodules: `git worktree add` leaves them empty, and
//! a project whose workspace lists one (ZetesisPortal's `payload-agents`)
//! cannot even install its dependencies then.

use std::path::Path;

use crate::vcs::git_cmd;

/// A submodule as `.gitmodules` lists it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Submodule {
    pub name: String,
    pub path: String,
}

/// The submodules the checkout at `checkout` lists in its `.gitmodules`.
pub fn listed(checkout: &str) -> Vec<Submodule> {
    let Ok(out) = git_cmd(checkout, &["config", "-f", GITMODULES, "--get-regexp", PATH_KEYS]) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for line in out.lines() {
        let Some((key, path)) = line.split_once(' ') else { continue };
        let Some(rest) = key.strip_prefix(SECTION) else { continue };
        let Some(name) = rest.strip_suffix(PATH_SUFFIX) else { continue };
        found.push(Submodule { name: name.to_string(), path: path.trim().to_string() });
    }
    found
}

const GITMODULES: &str = ".gitmodules";
const PATH_KEYS: &str = r"^submodule\..*\.path$";
const SECTION: &str = "submodule.";
const PATH_SUFFIX: &str = ".path";

/// Fills the submodules of the new worktree at `worktree` from the main
/// checkout at `repo`: no network, and nothing of main changed (the URL is
/// given for this run only). Each keeps the remote main's has. One main has
/// not filled is left empty, as it is in main.
pub fn bring(repo: &str, worktree: &str) {
    for submodule in listed(worktree) {
        let source = Path::new(repo).join(&submodule.path);
        if !source.join(GIT_LINK).exists() {
            continue;
        }
        let source_text = source.to_string_lossy();
        let local_url = format!("submodule.{}.url={source_text}", submodule.name);
        let args = ["-c", FILE_PROTOCOL, "-c", &local_url, "submodule", "update", "--init", "--", &submodule.path];
        if git_cmd(worktree, &args).is_err() {
            continue;
        }
        let Ok(remote) = git_cmd(&source_text, &["remote", "get-url", ORIGIN]) else { continue };
        let filled = Path::new(worktree).join(&submodule.path);
        let _ = git_cmd(&filled.to_string_lossy(), &["remote", "set-url", ORIGIN, remote.trim()]);
    }
}

const GIT_LINK: &str = ".git";
const ORIGIN: &str = "origin";
// Git refuses a local path as a submodule's URL unless told it may.
const FILE_PROTOCOL: &str = "protocol.file.allow=always";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    /// ZetesisPortal: `payload-agents/` was empty in the worktree, so
    /// `pnpm install` could not find the workspace packages it holds.
    #[test]
    fn a_new_task_has_its_submodules_from_the_main_checkout_and_main_is_left_alone() {
        let upstream = repo("submodule-upstream");
        commit_file(&upstream.0, "inside\n", "sub");
        let main = repo("submodule-main");
        commit_file(&main.0, "base\n", "base");
        let url = upstream.0.to_str().unwrap();
        run(&main.0, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", url, "agents"]);
        run(&main.0, &["commit", "-qm", "agents"]);
        let config_before = std::fs::read_to_string(main.0.join(".git/config")).unwrap();
        // The upstream is gone: what the task gets comes from main's checkout.
        let moved = upstream.0.with_file_name(format!("{}-gone", upstream.0.file_name().unwrap().to_string_lossy()));
        std::fs::rename(&upstream.0, &moved).unwrap();

        let root = main.0.to_str().unwrap();
        let task = main.0.with_file_name(format!("{}-task", main.0.file_name().unwrap().to_string_lossy()));
        let base = crate::vcs::current_branch(root).unwrap();
        crate::tasks::create_at(root, task.to_str().unwrap(), "feat/x", &base).unwrap();

        assert_eq!(std::fs::read_to_string(task.join("agents/file.txt")).unwrap(), "inside\n");
        let origin = run(&task.join("agents"), &["remote", "get-url", "origin"]);
        assert_eq!(origin.trim(), url, "the submodule keeps its own remote");
        assert_eq!(std::fs::read_to_string(main.0.join(".git/config")).unwrap(), config_before);
        let _ = std::fs::remove_dir_all(&task);
        let _ = std::fs::remove_dir_all(&moved);
    }

    /// ZetesisPortal: git refuses to remove any worktree holding submodules,
    /// even a clean one; Bento removes it when nothing in it, submodules
    /// included, is unsaved, and still keeps one with unsaved work.
    #[test]
    fn a_clean_task_with_submodules_is_deleted_and_a_dirty_one_kept() {
        let upstream = repo("submodule-del-up");
        commit_file(&upstream.0, "inside\n", "sub");
        let main = repo("submodule-del-main");
        commit_file(&main.0, "base\n", "base");
        run(&main.0, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", upstream.0.to_str().unwrap(), "agents"]);
        run(&main.0, &["commit", "-qm", "agents"]);
        let root = main.0.to_str().unwrap();
        let base = crate::vcs::current_branch(root).unwrap();
        let task = main.0.with_file_name(format!("{}-task", main.0.file_name().unwrap().to_string_lossy()));
        let task_path = task.to_str().unwrap();
        crate::tasks::create_at(root, task_path, "feat/x", &base).unwrap();

        std::fs::write(task.join("agents/file.txt"), "changed\n").unwrap();
        assert!(crate::tasks::remove(root, task_path, false).is_err(), "unsaved work in a submodule is kept");
        assert!(task.join("agents/file.txt").exists());

        run(&task.join("agents"), &["checkout", "-q", "--", "file.txt"]);
        crate::tasks::remove(root, task_path, false).unwrap();
        assert!(!task.exists());
    }

    /// Tech Review made its worktrees with its own `git worktree add`: one of
    /// ZetesisPortal's came with its submodule empty, as tasks did before.
    #[test]
    fn a_review_worktree_has_its_submodules_from_the_main_checkout_too() {
        let upstream = repo("submodule-review-up");
        commit_file(&upstream.0, "inside\n", "sub");
        let main = repo("submodule-review-main");
        commit_file(&main.0, "base\n", "base");
        run(&main.0, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", upstream.0.to_str().unwrap(), "agents"]);
        run(&main.0, &["commit", "-qm", "agents"]);
        run(&main.0, &["branch", "feat/review-me"]);
        let root = main.0.to_str().unwrap();

        let task = crate::review_task::ensure_task(root, Some("feat/review-me")).unwrap();

        assert_eq!(std::fs::read_to_string(std::path::Path::new(&task).join("agents/file.txt")).unwrap(), "inside\n");
        let _ = std::fs::remove_dir_all(&task);
    }

    #[test]
    fn a_project_without_submodules_has_none_listed() {
        let plain = repo("submodule-none");
        commit_file(&plain.0, "base\n", "base");
        assert!(listed(plain.0.to_str().unwrap()).is_empty());
    }
}
