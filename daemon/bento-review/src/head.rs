//! The branch a folder is on, read from git's `HEAD` file instead of asking
//! `git` (`vcs::current_branch` tries this first): what is looked at every
//! few seconds for every terminal must not start a process each time.

use std::path::{Path, PathBuf};

/// The branch `cwd` is on, or none: not in a repository, or on no branch
/// (a detached `HEAD`, a name `vcs::current_branch` would refuse too).
pub fn branch_on_disk(cwd: &str) -> Option<String> {
    let git_dir = git_dir_above(Path::new(cwd))?;
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")?;
    let is_usable = !branch.is_empty() && crate::vcs::is_safe_branch(branch);
    if !is_usable {
        return None;
    }
    Some(branch.to_string())
}

/// The git directory of the repository `dir` is in: its `.git` folder, or
/// where a worktree's `.git` file points.
fn git_dir_above(dir: &Path) -> Option<PathBuf> {
    for folder in dir.ancestors() {
        let dot_git = folder.join(".git");
        if dot_git.is_dir() {
            return Some(dot_git);
        }
        if !dot_git.is_file() {
            continue;
        }
        let pointer = std::fs::read_to_string(&dot_git).ok()?;
        let target = pointer.trim().strip_prefix("gitdir: ")?;
        return Some(folder.join(target.trim()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    #[test]
    fn the_branch_is_read_at_the_repos_root_and_below_it() {
        let repo = repo("head-root");
        commit_file(&repo.0, "one", "first");
        run(&repo.0, &["checkout", "-qb", "feat/fast"]);
        let below = repo.0.join("src").join("deep");
        std::fs::create_dir_all(&below).unwrap();
        assert_eq!(branch_on_disk(&repo.0.display().to_string()).as_deref(), Some("feat/fast"));
        assert_eq!(branch_on_disk(&below.display().to_string()).as_deref(), Some("feat/fast"));
    }

    #[test]
    fn a_worktree_says_its_own_branch() {
        let repo = repo("head-worktree");
        commit_file(&repo.0, "one", "first");
        let worktree = repo.0.with_extension("wt");
        run(&repo.0, &["worktree", "add", "-qb", "task/x", &worktree.display().to_string()]);
        assert_eq!(branch_on_disk(&worktree.display().to_string()).as_deref(), Some("task/x"));
        let _ = std::fs::remove_dir_all(&worktree);
    }

    #[test]
    fn a_detached_head_or_no_repo_has_no_branch() {
        let repo = repo("head-detached");
        commit_file(&repo.0, "one", "first");
        let commit = run(&repo.0, &["rev-parse", "HEAD"]);
        run(&repo.0, &["checkout", "-q", commit.trim()]);
        assert_eq!(branch_on_disk(&repo.0.display().to_string()), None);
        assert_eq!(branch_on_disk("/"), None);
    }
}
