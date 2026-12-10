//! What was done to a task, through the real store path. Its own test binary
//! so it can point `HOME` at a temp directory without racing the unit tests.

use std::path::Path;
use std::process::Command;

use bento_review::operations::{list, record, OperationStatus};

fn git(cwd: &Path, args: &[&str]) {
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"];
    let out = Command::new("git").args(identity).args(args).current_dir(cwd).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A new task in the same folder must not start with the old one's history.
#[test]
fn a_deleted_task_takes_its_operations_with_it() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", home.path());
    let root = home.path().canonicalize().unwrap();
    let (repo, task) = (root.join("repo"), root.join("repo-task"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    git(&repo, &["worktree", "add", "-qb", "feat/x", task.to_str().unwrap()]);
    let (repo, task) = (repo.to_str().unwrap(), task.to_str().unwrap());

    record(task, "push", OperationStatus::Error, "rejected").unwrap();
    record(repo, "commit", OperationStatus::Success, "base").unwrap();
    assert_eq!(list(task).len(), 1);

    bento_review::tasks::delete(repo, task, false).unwrap();
    assert!(list(task).is_empty());
    assert_eq!(list(repo).len(), 1, "the other ones keep theirs");
}
