//! A repo's worktrees: where they are, on which branch and at which commit.
//! It's what the task panel calls "tasks", and what's needed to be able to
//! ask from the phone "what is each branch up to?".

use serde::Serialize;

use crate::vcs::git_cmd;
use crate::worktree_origin::{self, Origin};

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
    /// The panel it belongs to: Tasks, or Tech Review when a review made it
    /// (`crate::worktree_origin`).
    pub origin: Origin,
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
        origin: Origin::Task,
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
/// The worktree among `worktrees` that has `branch` checked out, the main
/// checkout included; a remote's name of it (`origin/feat/x`) is the branch.
pub fn worktree_of_branch_in(worktrees: &[WorktreeInfo], branch: &str) -> Option<WorktreeInfo> {
    if branch.is_empty() {
        return None;
    }
    let wanted = local_name(branch);
    let found = worktrees.iter().find(|worktree| worktree.branch.as_deref() == Some(wanted))?;
    Some(found.clone())
}

/// What a remote calls a branch (`origin/feat/x`, `remotes/origin/feat/x`).
const REMOTE_PREFIXES: [&str; 2] = ["remotes/origin/", "origin/"];

fn local_name(branch: &str) -> &str {
    for prefix in REMOTE_PREFIXES {
        if let Some(local) = branch.strip_prefix(prefix) {
            return local;
        }
    }
    branch
}

/// The worktree of the repo at `repo` that has `branch` checked out.
pub fn worktree_of_branch(repo: &str, branch: &str) -> Option<WorktreeInfo> {
    worktree_of_branch_in(&list(repo), branch)
}

pub fn list(cwd: &str) -> Vec<WorktreeInfo> {
    let Ok(raw) = git_cmd(cwd, &["worktree", "list", "--porcelain"]) else { return Vec::new() };
    let listed = parse_worktrees(&raw);
    if !needs_pruning(&raw) && !any_missing(&listed) {
        return with_origins(listed);
    }
    let _ = git_cmd(cwd, &["worktree", "prune"]);
    let listed = git_cmd(cwd, &["worktree", "list", "--porcelain"])
        .map(|raw| parse_worktrees(&raw))
        .unwrap_or_default();
    with_origins(listed)
}

/// Each worktree with the panel it belongs to: one small read per worktree.
fn with_origins(mut listed: Vec<WorktreeInfo>) -> Vec<WorktreeInfo> {
    for worktree in &mut listed {
        if worktree.is_main {
            continue;
        }
        worktree.origin = worktree_origin::of(&worktree.path);
    }
    listed
}

/// `cwd`'s worktrees that are Tasks': the repo's own folder and every task,
/// without the ones a review made.
pub fn tasks(cwd: &str) -> Vec<WorktreeInfo> {
    of_origin(cwd, Origin::Task)
}

/// The worktrees reviews in Tech Review made for the branches they review.
pub fn reviews(cwd: &str) -> Vec<WorktreeInfo> {
    of_origin(cwd, Origin::Review)
}

fn of_origin(cwd: &str, wanted: Origin) -> Vec<WorktreeInfo> {
    let mut found = Vec::new();
    for worktree in list(cwd) {
        if worktree.origin != wanted {
            continue;
        }
        found.push(worktree);
    }
    found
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
    #[test]
    fn a_branch_is_found_in_the_worktree_that_has_it_by_any_of_its_names() {
        let worktree = |path: &str, branch: Option<&str>| WorktreeInfo { path: path.into(), branch: branch.map(str::to_string), head: String::new(), bare: false, is_main: false, origin: Origin::Task };
        let listed = [worktree("/r", Some("main")), worktree("/r.worktrees/feat-x", Some("feat/x")), worktree("/r.worktrees/d", None)];
        assert_eq!(worktree_of_branch_in(&listed, "feat/x").map(|found| found.path), Some("/r.worktrees/feat-x".to_string()));
        assert_eq!(worktree_of_branch_in(&listed, "origin/feat/x").map(|found| found.path), Some("/r.worktrees/feat-x".to_string()));
        assert_eq!(worktree_of_branch_in(&listed, "remotes/origin/main").map(|found| found.path), Some("/r".to_string()));
        assert!(worktree_of_branch_in(&listed, "feat/y").is_none());
        assert!(worktree_of_branch_in(&listed, "").is_none());
    }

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
    fn a_worktree_a_review_made_is_listed_in_reviews_not_in_tasks() {
        let repo = crate::test_support::repo("wt-origin");
        crate::test_support::commit_file(&repo.0, "base\n", "base");
        let name = repo.0.file_name().unwrap().to_string_lossy().to_string();
        let task = repo.0.with_file_name(format!("{name}-task"));
        let review = repo.0.with_file_name(format!("{name}-review"));
        crate::test_support::run(&repo.0, &["worktree", "add", "-q", "-b", "task", task.to_str().unwrap()]);
        crate::test_support::run(&repo.0, &["worktree", "add", "-q", "-b", "review", review.to_str().unwrap()]);
        crate::worktree_origin::mark_review(review.to_str().unwrap()).unwrap();
        let cwd = repo.0.to_str().unwrap();

        let mut tasks_branches = Vec::new();
        for worktree in tasks(cwd) {
            tasks_branches.push(worktree.branch);
        }
        let tasks = tasks_branches;
        let reviews = reviews(cwd);

        assert_eq!(tasks.len(), 2, "{tasks:?}");
        assert!(!tasks.contains(&Some("review".to_string())));
        assert_eq!(reviews.len(), 1);
        assert_eq!(reviews[0].branch.as_deref(), Some("review"));
        assert_eq!(reviews[0].origin, Origin::Review);
        let _ = std::fs::remove_dir_all(task);
        let _ = std::fs::remove_dir_all(review);
    }

    #[test]
    fn empty_output_is_no_worktrees() {
        assert!(parse_worktrees("").is_empty());
    }
}
