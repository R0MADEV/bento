//! A repo's worktrees: where they are, on which branch and at which commit.
//! It's what the task panel calls "tasks", and what's needed to be able to
//! ask from the phone "what is each branch up to?".

use serde::Serialize;

use crate::vcs::git_cmd;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub head: String,
    pub bare: bool,
    /// The repo's own folder, which git lists first: not a task, so it has
    /// nothing to delete. Every client asks this rather than comparing paths.
    pub is_main: bool,
}


pub fn parse_worktrees(raw: &str) -> Vec<WorktreeInfo> {
    // Git for Windows may emit CRLF even when stdout is captured through a
    // pipe. Normalize record separators before splitting porcelain blocks.
    let normalized = raw.replace("\r\n", "\n");
    let mut worktrees = Vec::new();
    for (index, block) in normalized.trim().split("\n\n").enumerate() {
        let Some(worktree) = parse_block(index, block) else { continue };
        // A review's read-only checkout, alive while it lasts: the daemon's,
        // never a task of anyone's.
        if is_review_checkout(&worktree.path) {
            continue;
        }
        worktrees.push(worktree);
    }
    worktrees
}

/// Whether `path` is one of the checkouts a review reads from
/// (`worktree::prepare_branch_context`), named so wherever the temp folder is.
fn is_review_checkout(path: &str) -> bool {
    let name = std::path::Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or("");
    name.starts_with(crate::worktree::CONTEXT_PREFIX)
}

/// One porcelain block; none for a bare repository or one missing its path
/// or HEAD. The first block is the main worktree.
fn parse_block(index: usize, block: &str) -> Option<WorktreeInfo> {
    let mut path = None;
    let mut head = None;
    let mut branch = None;
    let mut bare = false;
    for line in block.lines() {
        if let Some(value) = line.strip_prefix("worktree ") {
            path = Some(value.to_string());
        }
        if let Some(value) = line.strip_prefix("HEAD ") {
            head = Some(value.to_string());
        }
        if let Some(value) = line.strip_prefix("branch refs/heads/") {
            branch = Some(value.to_string());
        }
        if line == "bare" {
            bare = true;
        }
    }
    if bare {
        return None;
    }
    Some(WorktreeInfo {
        path: path?,
        head: head?,
        branch,
        bare,
        is_main: index == 0,
    })
}

/// Whether git marks a listed worktree as prunable: its folder was deleted by
/// hand, without `git worktree remove`.
pub fn needs_pruning(raw: &str) -> bool {
    for line in raw.lines() {
        if line.trim_start().starts_with("prunable") {
            return true;
        }
    }
    false
}

/// `cwd`'s worktrees. Dead references (folders deleted by hand) are pruned
/// first, but only when there is one: pruning on every listing wrote to the
/// repo every few seconds for nothing.
pub fn list(cwd: &str) -> Vec<WorktreeInfo> {
    let Ok(raw) = git_cmd(cwd, &["worktree", "list", "--porcelain"]) else { return Vec::new() };
    let listed = parse_worktrees(&raw);
    if !needs_pruning(&raw) && !any_missing(&listed) {
        return listed;
    }
    let _ = git_cmd(cwd, &["worktree", "prune"]);
    git_cmd(cwd, &["worktree", "list", "--porcelain"])
        .map(|raw| parse_worktrees(&raw))
        .unwrap_or_default()
}

/// A git too old to say "prunable" still lists the dead folder.
fn any_missing(listed: &[WorktreeInfo]) -> bool {
    for worktree in listed {
        if !std::path::Path::new(&worktree.path).exists() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORCELAIN: &str = "worktree /repo\nHEAD abc123\nbranch refs/heads/main\n\nworktree /repo/tarea\nHEAD def456\nbranch refs/heads/feat/x\n\n";

    /// A review's read-only checkout is a worktree of the repo while the
    /// review lasts: it showed in Tasks as a task "(sin rama)".
    #[test]
    fn a_review_s_own_checkout_is_not_a_task() {
        let raw = "worktree /repo\nHEAD a\nbranch refs/heads/main\n\nworktree /private/var/folders/x/T/bento-review-context-3818f7cf-18f5-40869-1\nHEAD b\ndetached\n\n";
        let listed = parse_worktrees(raw);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].path, "/repo");
    }

    #[test]
    fn reads_each_worktree_with_its_branch() {
        let list = parse_worktrees(PORCELAIN);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert_eq!(list[1].path, "/repo/tarea");
        assert_eq!(list[1].branch.as_deref(), Some("feat/x"));
    }

    #[test]
    fn the_repo_s_own_folder_is_the_one_git_lists_first() {
        let list = parse_worktrees(PORCELAIN);
        assert_eq!(list.iter().map(|wt| wt.is_main).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_detached_worktree_has_no_branch() {
        let list = parse_worktrees("worktree /repo\nHEAD abc123\ndetached\n\n");
        assert!(list[0].branch.is_none());
    }

    #[test]
    fn a_bare_repo_entry_is_not_a_worktree() {
        let raw = "worktree /repo\nHEAD abc123\nbranch refs/heads/main\n\nworktree /bare\nHEAD def456\nbare\n";
        let list = parse_worktrees(raw);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, "/repo");
        assert!(!list[0].bare);
    }

    #[test]
    fn windows_crlf_records_parse_too() {
        // Git for Windows writes CRLF even when output goes through a pipe,
        // and a path can contain spaces.
        let raw = "worktree C:\\repo\r\nHEAD abc123\r\nbranch refs/heads/main\r\n\r\nworktree C:\\repo task\r\nHEAD def456\r\nbranch refs/heads/task/e2e\r\n";
        let list = parse_worktrees(raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].path, "C:\\repo");
        assert_eq!(list[1].path, "C:\\repo task");
        assert_eq!(list[1].branch.as_deref(), Some("task/e2e"));
    }

    /// Pruning ran on every listing, a write every few seconds per project;
    /// it now runs only when git says there is something to prune.
    #[test]
    fn a_block_git_marks_prunable_says_so() {
        let raw = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /gone\nHEAD def\nbranch refs/heads/x\nprunable gitdir file points to non-existent location\n\n";
        assert!(needs_pruning(raw));
        assert!(!needs_pruning(PORCELAIN));
    }

    #[test]
    fn a_worktree_deleted_by_hand_is_not_listed() {
        let repo = crate::test_support::repo("wt-gone");
        crate::test_support::commit_file(&repo.0, "base\n", "base");
        let gone = repo.0.with_file_name(format!("{}-gone", repo.0.file_name().unwrap().to_string_lossy()));
        crate::test_support::run(&repo.0, &["worktree", "add", "-q", "-b", "gone", gone.to_str().unwrap()]);
        std::fs::remove_dir_all(&gone).unwrap();

        let listed = list(repo.0.to_str().unwrap());

        assert_eq!(listed.len(), 1);
        assert!(listed[0].is_main);
    }

    #[test]
    fn empty_output_is_no_worktrees() {
        assert!(parse_worktrees("").is_empty());
    }
}
