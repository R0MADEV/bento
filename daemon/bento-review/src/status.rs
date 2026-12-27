//! The worktree's status: what's pending, the full diff (untracked files
//! included) and the report before rewriting history. No
//! UI: used by the panel, the daemon and the CLI.

use serde::Serialize;

use crate::branches::is_git_repo;
use crate::vcs::{current_branch, diff_no_index, git_cmd, is_safe_branch, resolve_git_dir, untracked_files};

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// The raw porcelain: the panel uses it to draw the file list.
    pub raw: String,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub total: u32,
}

/// The count is done by `tasks::parse_status`; here only the raw
/// porcelain is added.
pub fn parse_status(raw: String) -> GitStatus {
    let counts = crate::tasks::parse_status(&raw);
    GitStatus {
        raw,
        staged: counts.staged,
        unstaged: counts.unstaged,
        untracked: counts.untracked,
        total: counts.total,
    }
}

pub fn status(cwd: &str) -> Result<GitStatus, String> {
    git_cmd(cwd, &["status", "--porcelain"]).map(parse_status)
}

/// Untracked files don't show up in `git diff`, but for reviewing they do
/// count: they're added one by one as a diff against /dev/null.
fn append_untracked_diffs(cwd: &str, combined: &mut String) {
    combined.push_str(&untracked_diffs(cwd));
}

/// How many new files are diffed at once.
const UNTRACKED_AT_ONCE: usize = 8;

/// Every new file's whole-file diff, in the order git lists them. One git per
/// file, run side by side: one after the other, a task with dozens of new
/// files took about a second to show its changes.
fn untracked_diffs(cwd: &str) -> String {
    let files = untracked_files(cwd);
    let mut combined = String::new();
    for group in files.chunks(UNTRACKED_AT_ONCE) {
        let diffs = std::thread::scope(|scope| {
            let mut running = Vec::new();
            for file in group {
                running.push(scope.spawn(move || diff_no_index(cwd, file)));
            }
            let mut diffs = Vec::new();
            for handle in running {
                diffs.push(handle.join().unwrap_or_default());
            }
            diffs
        });
        for diff in diffs {
            combined.push_str(&diff);
        }
    }
    combined
}

/// Everything uncommitted, new files included.
pub fn worktree_diff(cwd: &str) -> Result<String, String> {
    let mut combined = git_cmd(cwd, &["diff", "--no-ext-diff", "HEAD"])?;
    append_untracked_diffs(cwd, &mut combined);
    Ok(combined)
}

/// The branch's accumulated diff against `base` (three-dot range).
pub fn branch_diff(cwd: &str, base: &str) -> Result<String, String> {
    if !is_safe_branch(base) {
        return Err(format!("unsafe base branch: {base}"));
    }
    if !is_git_repo(cwd) {
        return Err("not a git repository".into());
    }
    // The local ref first; if it doesn't exist, origin's. The original error
    // is kept so a passing failure isn't swallowed.
    git_cmd(cwd, &["diff", &format!("{base}...HEAD")]).or_else(|first_error| {
        git_cmd(cwd, &["diff", &format!("origin/{base}...HEAD")]).map_err(|_| first_error)
    })
}

/// From `base` to the worktree as it is: committed, staged, unstaged
/// and untracked.
pub fn review_worktree_diff(cwd: &str, base: &str) -> Result<String, String> {
    if !is_git_repo(cwd) {
        return Err("not a git repository".into());
    }
    if !is_safe_branch(base) {
        return Err(format!("unsafe base: {base}"));
    }
    let mut combined = git_cmd(cwd, &["diff", "--no-ext-diff", base, "--"])?;
    append_untracked_diffs(cwd, &mut combined);
    Ok(combined)
}

/// The `git status --porcelain` codes where both sides touched the
/// file: that's an unresolved conflict.
const CONFLICT_CODES: [&str; 7] = ["UU", "AA", "DD", "AU", "UA", "DU", "UD"];

/// The conflicted files of an already-read porcelain.
pub fn parse_conflicted(porcelain: &str) -> Vec<String> {
    let mut conflicted = Vec::new();
    for line in porcelain.lines() {
        let is_conflict = line.len() >= 2 && CONFLICT_CODES.contains(&&line[..2]);
        if !is_conflict {
            continue;
        }
        conflicted.push(line[2..].trim().to_string());
    }
    conflicted
}

/// The files left in conflict in the worktree.
pub fn conflicted_files(cwd: &str) -> Result<Vec<String>, String> {
    git_cmd(cwd, &["status", "--porcelain"]).map(|raw| parse_conflicted(&raw))
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct RewritePreflight {
    pub branch: String,
    pub base: String,
    pub dirty: bool,
    pub operation: String,
    pub upstream: String,
    pub published_commits: u32,
    pub protected_base: bool,
    pub signing: bool,
    pub hooks: Vec<String>,
}

/// Read-only report before rewriting a task's history, so every risk
/// can be flagged before git starts, not after.
pub fn rewrite_preflight(cwd: &str, base: &str) -> Result<RewritePreflight, String> {
    if !is_safe_branch(base) {
        return Err(format!("unsafe base branch: {base}"));
    }
    let branch = current_branch(cwd)?;
    let dirty = !git_cmd(cwd, &["status", "--porcelain"])?.trim().is_empty();
    let git_dir = resolve_git_dir(cwd);
    let operation = if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists()
    {
        "rebase"
    } else if git_dir.join("MERGE_HEAD").exists() {
        "merge"
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        "cherry-pick"
    } else if git_dir.join("REVERT_HEAD").exists() {
        "revert"
    } else {
        ""
    };
    let upstream = git_cmd(cwd, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .unwrap_or_default()
        .trim()
        .to_string();
    let published_commits = if upstream.is_empty() {
        0
    } else {
        git_cmd(cwd, &["rev-list", "--count", &format!("origin/{base}..@{{u}}")])
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or(0)
    };
    let mut hooks = Vec::new();
    for name in ["pre-rebase", "pre-commit", "commit-msg"] {
        if !git_dir.join("hooks").join(name).exists() {
            continue;
        }
        hooks.push(name.to_string());
    }
    let signing = git_cmd(cwd, &["config", "--bool", "commit.gpgsign"])
        .map(|value| value.trim() == "true")
        .unwrap_or(false);
    let protected_base = branch == base || matches!(branch.as_str(), "main" | "master");
    Ok(RewritePreflight {
        branch,
        base: base.to_string(),
        dirty,
        operation: operation.into(),
        upstream,
        published_commits,
        protected_base,
        signing,
        hooks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::fs;

    #[test]
    fn review_worktree_diff_includes_committed_uncommitted_and_untracked_changes() {
        let repo = repo("review-worktree-diff");
        commit_file(&repo.0, "base\n", "base");
        let base = run(&repo.0, &["branch", "--show-current"]).trim().to_string();
        run(&repo.0, &["checkout", "-qb", "feat/task"]);
        commit_file(&repo.0, "committed\n", "task commit");
        fs::write(repo.0.join("file.txt"), "working\n").unwrap();
        fs::write(repo.0.join("new.txt"), "untracked\n").unwrap();

        let diff = review_worktree_diff(repo.0.to_str().unwrap(), &base).unwrap();
        assert!(diff.contains("diff --git a/file.txt b/file.txt"), "{diff}");
        assert!(diff.contains("+working"), "{diff}");
        assert!(diff.contains("diff --git a/new.txt b/new.txt"), "{diff}");
        assert!(diff.contains("+untracked"), "{diff}");
    }

    #[test]
    fn worktree_diff_includes_untracked_files_without_staging_them() {
        let repo = repo("untracked");
        commit_file(&repo.0, "base\n", "base");
        fs::write(repo.0.join("new.txt"), "new content\n").unwrap();
        let diff = worktree_diff(repo.0.to_str().unwrap()).unwrap();
        assert!(diff.contains("diff --git a/new.txt b/new.txt"), "{diff}");
        assert!(diff.contains("+new content"), "{diff}");
        assert_eq!(run(&repo.0, &["status", "--short"]).trim(), "?? new.txt");
    }

    /// One git per new file, one after the other: a task with dozens of new
    /// files took about a second to show its changes. They run side by side
    /// now, and come out in the order git lists them.
    #[test]
    fn many_new_files_come_out_whole_and_in_git_s_order() {
        let repo = repo("many-untracked");
        commit_file(&repo.0, "base\n", "base");
        for index in 0..24 {
            fs::write(repo.0.join(format!("new{index:02}.txt")), format!("content {index}\n")).unwrap();
        }
        let cwd = repo.0.to_str().unwrap();
        let diff = worktree_diff(cwd).unwrap();
        let mut expected = String::new();
        for file in untracked_files(cwd) {
            expected.push_str(&diff_no_index(cwd, &file));
        }
        assert_eq!(untracked_diffs(cwd), expected);
        assert!(diff.ends_with(&expected));
    }

    #[test]
    fn a_base_that_is_not_a_branch_name_is_refused() {
        let repo = repo("unsafe-base");
        commit_file(&repo.0, "base\n", "base");
        let cwd = repo.0.to_str().unwrap();
        assert!(branch_diff(cwd, "main; rm -rf /").is_err());
        assert!(review_worktree_diff(cwd, "../evil").is_err());
        assert!(rewrite_preflight(cwd, "--upload-pack=evil").is_err());
    }

    #[test]
    fn rewrite_preflight_reports_dirty_published_signing_and_hooks() {
        let repo = repo("preflight");
        commit_file(&repo.0, "root\n", "root");
        run(&repo.0, &["branch", "-M", "main"]);
        run(&repo.0, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        run(&repo.0, &["checkout", "-qb", "task"]);
        commit_file(&repo.0, "task\n", "task commit");
        run(&repo.0, &["branch", "published", "HEAD"]);
        run(&repo.0, &["branch", "--set-upstream-to=published"]);
        run(&repo.0, &["config", "commit.gpgsign", "true"]);
        let hooks = resolve_git_dir(repo.0.to_str().unwrap()).join("hooks");
        fs::write(hooks.join("pre-rebase"), "#!/bin/sh\n").unwrap();
        fs::write(repo.0.join("dirty.txt"), "dirty\n").unwrap();

        let report = rewrite_preflight(repo.0.to_str().unwrap(), "main").unwrap();
        assert!(report.dirty);
        assert_eq!(report.published_commits, 1);
        assert!(report.signing);
        assert!(report.hooks.contains(&"pre-rebase".to_string()));
    }

    #[test]
    fn every_unmerged_porcelain_code_counts_as_a_conflict() {
        let porcelain = "UU both.txt\nAA added.txt\nDD deleted.txt\nAU a.txt\nUA b.txt\nDU c.txt\nUD d.txt\n M limpio.txt\n?? nuevo.txt\n";
        assert_eq!(
            parse_conflicted(porcelain),
            vec!["both.txt", "added.txt", "deleted.txt", "a.txt", "b.txt", "c.txt", "d.txt"]
        );
        assert!(parse_conflicted(" M solo-modificado.txt\n").is_empty());
        assert!(parse_conflicted("").is_empty());
    }

    #[test]
    fn parses_typed_status_counts_and_preserves_porcelain() {
        let raw = " M a.txt\nM  b.txt\nMM c.txt\n?? d.txt\n".to_string();
        let status = parse_status(raw.clone());
        assert_eq!(status.raw, raw);
        assert_eq!(
            (status.staged, status.unstaged, status.untracked, status.total),
            (2, 2, 1, 4)
        );
    }
}
