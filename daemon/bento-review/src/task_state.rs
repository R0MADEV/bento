//! A task's pending changes and how far it is from its upstream, from one
//! `git status --porcelain=v2 --branch`. It took three git calls per task
//! (status, the upstream's name, the counts), and a project's task list asks
//! for every task every few seconds.

use crate::tasks::{sync_state, TaskStatus, Upstream};
use crate::vcs::git_cmd;

/// What a task has pending and where it stands against its upstream.
pub fn task_state(cwd: &str) -> (TaskStatus, Upstream) {
    let raw = git_cmd(cwd, &["status", "--porcelain=v2", "--branch"]).unwrap_or_default();
    parse(&raw)
}

/// Reads `git status --porcelain=v2 --branch`. A change line is `1 XY …`,
/// `2 XY …` (a rename) or `u XY …` (a conflict), with `.` for a side that
/// didn't change; `? path` is untracked. The upstream counts come only when
/// the upstream still exists: one that was deleted on the remote is
/// "unpublished", as `rev-parse @{u}` said before.
pub fn parse(raw: &str) -> (TaskStatus, Upstream) {
    let mut status = TaskStatus::default();
    let mut name = None;
    let mut counts = None;
    for line in raw.lines() {
        if let Some(upstream) = line.strip_prefix("# branch.upstream ") {
            name = Some(upstream.trim().to_string());
            continue;
        }
        if let Some(ab) = line.strip_prefix("# branch.ab ") {
            counts = Some(read_counts(ab));
            continue;
        }
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        count_change(line, &mut status);
    }
    let upstream = match (name, counts) {
        (Some(name), Some((ahead, behind))) => Upstream { name: Some(name), state: sync_state(ahead, behind).into(), ahead, behind },
        _ => Upstream { name: None, state: "unpublished".into(), ahead: 0, behind: 0 },
    };
    (status, upstream)
}

fn count_change(line: &str, status: &mut TaskStatus) {
    status.total += 1;
    if line.starts_with("? ") {
        status.untracked += 1;
        return;
    }
    let mut fields = line.split(' ');
    let _kind = fields.next();
    let xy = fields.next().unwrap_or("..").as_bytes();
    let x = xy.first().copied().unwrap_or(b'.');
    let y = xy.get(1).copied().unwrap_or(b'.');
    if x != b'.' {
        status.staged += 1;
    }
    if y != b'.' {
        status.unstaged += 1;
    }
}

/// `+ahead -behind`.
fn read_counts(ab: &str) -> (u32, u32) {
    let mut ahead = 0;
    let mut behind = 0;
    for part in ab.split_whitespace() {
        if let Some(value) = part.strip_prefix('+') {
            ahead = value.parse().unwrap_or(0);
        }
        if let Some(value) = part.strip_prefix('-') {
            behind = value.parse().unwrap_or(0);
        }
    }
    (ahead, behind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::{parse_status, upstream_of};
    use crate::test_support::{commit_file, repo, run};
    use std::fs;
    use std::path::Path;

    /// What the three separate calls answered, to compare against.
    fn the_old_way(cwd: &str) -> (TaskStatus, Upstream) {
        (parse_status(&git_cmd(cwd, &["status", "--porcelain"]).unwrap_or_default()), upstream_of(cwd))
    }

    fn same(cwd: &str) {
        let (status, upstream) = task_state(cwd);
        let (old_status, old_upstream) = the_old_way(cwd);
        let read = (status.staged, status.unstaged, status.untracked, status.total);
        let old_read = (old_status.staged, old_status.unstaged, old_status.untracked, old_status.total);
        assert_eq!(read, old_read, "status of {cwd}");
        let up = (upstream.name, upstream.state, upstream.ahead, upstream.behind);
        let old_up = (old_upstream.name, old_upstream.state, old_upstream.ahead, old_upstream.behind);
        assert_eq!(up, old_up, "upstream of {cwd}");
    }

    fn with_origin(name: &str) -> (crate::test_support::TestRepo, crate::test_support::TestRepo) {
        let origin = repo(&format!("{name}-origin"));
        commit_file(&origin.0, "base\n", "base");
        let clone = repo(&format!("{name}-clone"));
        fs::remove_dir_all(&clone.0).unwrap();
        run(Path::new("/"), &["clone", "-q", origin.0.to_str().unwrap(), clone.0.to_str().unwrap()]);
        run(&clone.0, &["config", "user.email", "bento-tests@example.com"]);
        run(&clone.0, &["config", "user.name", "Bento Tests"]);
        (origin, clone)
    }

    #[test]
    fn a_task_with_every_kind_of_change_and_no_upstream_reads_the_same() {
        let task = repo("state-changes");
        commit_file(&task.0, "base\n", "base");
        fs::write(task.0.join("staged.txt"), "s\n").unwrap();
        run(&task.0, &["add", "staged.txt"]);
        fs::write(task.0.join("file.txt"), "changed\n").unwrap();
        fs::write(task.0.join("new.txt"), "n\n").unwrap();
        same(task.0.to_str().unwrap());
        let (status, upstream) = task_state(task.0.to_str().unwrap());
        assert_eq!((status.staged, status.unstaged, status.untracked), (1, 1, 1));
        assert_eq!(upstream.state, "unpublished");
    }

    #[test]
    fn a_staged_file_modified_again_and_a_rename_read_the_same() {
        let task = repo("state-both");
        commit_file(&task.0, "base\n", "base");
        fs::write(task.0.join("file.txt"), "one\n").unwrap();
        run(&task.0, &["add", "file.txt"]);
        fs::write(task.0.join("file.txt"), "two\n").unwrap();
        fs::write(task.0.join("other.txt"), "o\n").unwrap();
        run(&task.0, &["add", "other.txt"]);
        run(&task.0, &["commit", "-qm", "other"]);
        run(&task.0, &["mv", "other.txt", "moved.txt"]);
        same(task.0.to_str().unwrap());
    }

    #[test]
    fn a_task_synced_ahead_behind_or_diverged_reads_the_same() {
        let (origin, clone) = with_origin("state-sync");
        let cwd = clone.0.to_str().unwrap();
        same(cwd);
        assert_eq!(task_state(cwd).1.state, "synced");

        commit_file(&clone.0, "mine\n", "mine");
        same(cwd);
        commit_file(&origin.0, "theirs\n", "theirs");
        run(&clone.0, &["fetch", "-q"]);
        same(cwd);
        let (_, upstream) = task_state(cwd);
        assert_eq!((upstream.state.as_str(), upstream.ahead, upstream.behind), ("diverged", 1, 1));
        assert!(upstream.name.is_some());
    }

    #[test]
    fn a_task_whose_upstream_is_gone_reads_the_same() {
        let (origin, clone) = with_origin("state-gone");
        let cwd = clone.0.to_str().unwrap();
        run(&clone.0, &["checkout", "-qb", "feature"]);
        run(&clone.0, &["push", "-qu", "origin", "feature"]);
        run(&origin.0, &["branch", "-qD", "feature"]);
        run(&clone.0, &["fetch", "-q", "--prune"]);
        same(cwd);
    }
}
