//! Which badges a task's row carries, and in what order: commits ahead of and
//! behind its base, its pull request, where it stands against its upstream,
//! and whether it has changes. The rule the desktop's task list applies
//! (`tasksListRow.ts`), here so the CLI and the phone apply the same one; each
//! client words the badges in its own language.

use serde::{Deserialize, Serialize};

use crate::pr::PrStatus;

/// What a pull request's badge says first: failing checks, else pending
/// ones, else its state. Decided here so every client headlines the same
/// (`pr_headline`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum PrHeadline {
    Failed,
    Pending,
    State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum TaskBadge {
    /// Commits on the task that its base does not have, and the other way
    /// round. `behind` > 0 is the one that asks for a sync.
    AheadBehind { ahead: u32, behind: u32 },
    /// The pull request, by what matters most: failing checks, then pending
    /// ones, then its state (`OPEN`, `DRAFT`, `MERGED`, `CLOSED`).
    /// `attention` when checks fail or it conflicts with its base.
    Pr { state: String, failed: u32, pending: u32, attention: bool, headline: PrHeadline },
    /// A rebase stopped halfway, at step `current` of `total` when known.
    Rebase { current: Option<u32>, total: Option<u32> },
    /// The remote branch was rewritten under this one.
    RewrittenHistory,
    /// The remote has commits this branch does not.
    RemoteAhead { count: u32 },
    Unpublished,
    /// A backup of the branch that differs from it, ready to restore.
    Backup,
    Changes { count: u32 },
    Clean,
}

/// What a row needs to know to be badged. What a client does not know (the
/// daemon does not ask GitHub for pull requests) is left out and counts as
/// nothing to show. The daemon puts it together (`tasks.overview`); clients
/// read it from there.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", optional_fields))]
pub struct TaskFacts {
    /// Files with changes (`git status`).
    pub changes: u32,
    /// Against the base branch.
    pub ahead: u32,
    pub behind: u32,
    /// The upstream's state (`synced`, `ahead`, `behind`, `diverged`,
    /// `unpublished`) and how far behind it the branch is.
    pub upstream_state: String,
    pub upstream_behind: u32,
    pub pr: Option<PrStatus>,
    pub rebase_active: bool,
    pub rebase_current: Option<u32>,
    pub rebase_total: Option<u32>,
    pub backup_differs: bool,
}

impl TaskFacts {
    /// Adds what the worktree on disk says: a rebase stopped halfway, and a
    /// backup the branch has moved away from. What cannot be read counts as
    /// nothing to show.
    pub fn with_worktree_state(self, cwd: &str) -> TaskFacts {
        let rebase = active_rebase(cwd);
        let backup = moved_backup(cwd);
        self.with_states(rebase.as_ref(), backup.as_ref())
    }

    /// Adds a rebase stopped halfway and a backup the branch moved away from,
    /// already read (`active_rebase`, `moved_backup`).
    pub fn with_states(self, rebase: Option<&crate::rebase::RebaseStatus>, backup: Option<&crate::backup::BackupStatus>) -> TaskFacts {
        TaskFacts {
            rebase_active: rebase.is_some(),
            rebase_current: rebase.and_then(|status| status.current),
            rebase_total: rebase.and_then(|status| status.total),
            backup_differs: backup.is_some(),
            ..self
        }
    }
}

/// The rebase stopped halfway in `cwd`, if any. What cannot be read counts as
/// nothing to show.
pub fn active_rebase(cwd: &str) -> Option<crate::rebase::RebaseStatus> {
    let status = crate::rebase::status(cwd).ok()?;
    if !status.active {
        return None;
    }
    Some(status)
}

/// The backup the branch in `cwd` has moved away from, if any.
pub fn moved_backup(cwd: &str) -> Option<crate::backup::BackupStatus> {
    let backup = crate::backup::status(cwd).ok()?;
    let moved_away = backup.available && backup.different == Some(true);
    if !moved_away {
        return None;
    }
    Some(backup)
}

pub fn task_badges(facts: &TaskFacts) -> Vec<TaskBadge> {
    let mut badges = Vec::new();
    let has_moved = facts.ahead > 0 || facts.behind > 0;
    if has_moved {
        badges.push(TaskBadge::AheadBehind { ahead: facts.ahead, behind: facts.behind });
    }
    if let Some(pr) = &facts.pr {
        let conflicts = pr.mergeable.as_deref() == Some("CONFLICTING");
        let attention = pr.checks.failed > 0 || conflicts;
        let headline = pr_headline(pr.checks.failed, pr.checks.pending);
        badges.push(TaskBadge::Pr { state: pr.state.clone(), failed: pr.checks.failed, pending: pr.checks.pending, attention, headline });
    }
    if facts.rebase_active {
        badges.push(TaskBadge::Rebase { current: facts.rebase_current, total: facts.rebase_total });
    }
    match facts.upstream_state.as_str() {
        "diverged" => badges.push(TaskBadge::RewrittenHistory),
        "behind" => badges.push(TaskBadge::RemoteAhead { count: facts.upstream_behind }),
        "unpublished" => badges.push(TaskBadge::Unpublished),
        _ => {}
    }
    if facts.backup_differs {
        badges.push(TaskBadge::Backup);
    }
    badges.push(match facts.changes {
        0 => TaskBadge::Clean,
        count => TaskBadge::Changes { count },
    });
    badges
}

/// How many of the tasks are clean (no changes) and how many are up to date
/// (not behind their base): the two bars under the desktop's task list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TaskProgress {
    pub clean: u32,
    pub synced: u32,
    pub total: u32,
}

/// `tasks` is each task's (changes, commits behind its base).
pub fn task_progress(tasks: &[(u32, u32)]) -> TaskProgress {
    let count = |keep: fn(&(u32, u32)) -> bool| tasks.iter().filter(|task| keep(task)).count() as u32;
    TaskProgress {
        clean: count(|(changes, _)| *changes == 0),
        synced: count(|(_, behind)| *behind == 0),
        total: tasks.len() as u32,
    }
}

/// Whether a task matches what is typed in the filter: its branch or its
/// path contains it, ignoring case. An empty filter matches everything.
pub fn matches_filter(branch: Option<&str>, path: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    let in_branch = branch.unwrap_or_default().to_lowercase().contains(&needle);
    in_branch || path.to_lowercase().contains(&needle)
}

fn pr_headline(failed: u32, pending: u32) -> PrHeadline {
    if failed > 0 {
        return PrHeadline::Failed;
    }
    if pending > 0 {
        return PrHeadline::Pending;
    }
    PrHeadline::State
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr::ChecksReport;

    fn facts() -> TaskFacts {
        TaskFacts { upstream_state: "synced".into(), ..TaskFacts::default() }
    }

    fn pr(state: &str, failed: u32, pending: u32, mergeable: Option<&str>) -> PrStatus {
        PrStatus {
            state: state.into(),
            title: "t".into(),
            url: "u".into(),
            number: 1,
            base_ref_name: None,
            is_draft: None,
            mergeable: mergeable.map(String::from),
            review_decision: None,
            status_check_rollup: vec![],
            checks: ChecksReport { failed, pending, total: failed + pending, ..ChecksReport::default() },
        }
    }

    #[test]
    fn a_task_with_nothing_going_on_is_just_clean() {
        assert_eq!(task_badges(&facts()), [TaskBadge::Clean]);
    }

    #[test]
    fn the_badges_come_in_the_desktop_order() {
        let row = TaskFacts {
            changes: 3,
            ahead: 19,
            behind: 32,
            upstream_state: "unpublished".into(),
            pr: Some(pr("OPEN", 0, 0, None)),
            rebase_active: true,
            rebase_current: Some(2),
            rebase_total: Some(5),
            backup_differs: true,
            ..facts()
        };
        assert_eq!(task_badges(&row), [
            TaskBadge::AheadBehind { ahead: 19, behind: 32 },
            TaskBadge::Pr { state: "OPEN".into(), failed: 0, pending: 0, attention: false, headline: PrHeadline::State },
            TaskBadge::Rebase { current: Some(2), total: Some(5) },
            TaskBadge::Unpublished,
            TaskBadge::Backup,
            TaskBadge::Changes { count: 3 },
        ]);
    }

    #[test]
    fn ahead_or_behind_alone_still_shows() {
        assert_eq!(task_badges(&TaskFacts { ahead: 1, ..facts() })[0], TaskBadge::AheadBehind { ahead: 1, behind: 0 });
        assert_eq!(task_badges(&TaskFacts { behind: 4, ..facts() })[0], TaskBadge::AheadBehind { ahead: 0, behind: 4 });
    }

    #[test]
    fn a_pr_with_trouble_asks_for_attention() {
        let failing = pr("OPEN", 2, 1, None);
        let conflicting = pr("OPEN", 0, 0, Some("CONFLICTING"));
        let badge = |pr: &PrStatus| task_badges(&TaskFacts { pr: Some(pr.clone()), ..facts() })[0].clone();
        assert_eq!(badge(&failing), TaskBadge::Pr { state: "OPEN".into(), failed: 2, pending: 1, attention: true, headline: PrHeadline::Failed });
        assert_eq!(badge(&conflicting), TaskBadge::Pr { state: "OPEN".into(), failed: 0, pending: 0, attention: true, headline: PrHeadline::State });
    }

    #[test]
    fn a_pr_headlines_failing_checks_then_pending_ones_then_its_state() {
        let headline = |failed: u32, pending: u32| match &task_badges(&TaskFacts { pr: Some(pr("OPEN", failed, pending, None)), ..facts() })[0] {
            TaskBadge::Pr { headline, .. } => *headline,
            other => panic!("{other:?}"),
        };
        assert_eq!(headline(1, 3), PrHeadline::Failed);
        assert_eq!(headline(0, 3), PrHeadline::Pending);
        assert_eq!(headline(0, 0), PrHeadline::State);
    }

    #[test]
    fn the_upstream_only_speaks_when_something_is_off() {
        let upstream = |state: &str, behind: u32| task_badges(&TaskFacts { upstream_state: state.into(), upstream_behind: behind, ..facts() });
        assert_eq!(upstream("diverged", 2), [TaskBadge::RewrittenHistory, TaskBadge::Clean]);
        assert_eq!(upstream("behind", 2), [TaskBadge::RemoteAhead { count: 2 }, TaskBadge::Clean]);
        assert_eq!(upstream("unpublished", 0), [TaskBadge::Unpublished, TaskBadge::Clean]);
        assert_eq!(upstream("ahead", 0), [TaskBadge::Clean]);
        assert_eq!(upstream("synced", 0), [TaskBadge::Clean]);
    }

    #[test]
    fn it_travels_tagged_by_kind() {
        let json = serde_json::to_value(TaskBadge::Changes { count: 2 }).unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "changes", "count": 2 }));
    }

    #[test]
    fn progress_counts_clean_tasks_and_those_not_behind() {
        let progress = task_progress(&[(0, 0), (3, 0), (0, 5), (1, 2)]);
        assert_eq!(progress, TaskProgress { clean: 2, synced: 2, total: 4 });
        assert_eq!(task_progress(&[]), TaskProgress::default());
    }

    #[test]
    fn the_filter_looks_at_branch_and_path_ignoring_case() {
        assert!(matches_filter(Some("DEITU-1636-mobile"), "/r/deitu", "1636"));
        assert!(matches_filter(Some("feat/x"), "/r/IrOnTeC/deitu", "irontec"));
        assert!(matches_filter(None, "/r/deitu", "  "), "empty matches all");
        assert!(!matches_filter(Some("feat/x"), "/r/deitu", "ivoz"));
    }

    #[test]
    fn a_paused_rebase_without_steps_still_shows() {
        let paused = TaskFacts { rebase_active: true, ..facts() };
        assert_eq!(task_badges(&paused)[0], TaskBadge::Rebase { current: None, total: None });
    }

    /// What the app sends: camelCase, and whatever it does not know left out.
    #[test]
    fn facts_read_from_the_app_s_json_with_gaps() {
        let facts: TaskFacts = serde_json::from_value(serde_json::json!({ "changes": 2, "upstreamState": "behind", "upstreamBehind": 1 })).unwrap();
        assert_eq!(task_badges(&facts), [TaskBadge::RemoteAhead { count: 1 }, TaskBadge::Changes { count: 2 }]);
    }

    /// The worktree on disk says whether a rebase stopped halfway and whether
    /// the branch moved away from its last backup.
    #[test]
    fn the_worktree_tells_a_backup_that_differs() {
        use crate::test_support::{commit_file, repo};
        let repo = repo("facts-backup");
        commit_file(&repo.0, "one\n", "one");
        let path = repo.0.to_str().unwrap();
        let untouched = facts().with_worktree_state(path);
        assert!(!untouched.backup_differs && !untouched.rebase_active);

        crate::backup::create_history_backup(path).unwrap();
        assert!(!facts().with_worktree_state(path).backup_differs, "a backup where the branch is says nothing");
        commit_file(&repo.0, "two\n", "two");
        assert!(facts().with_worktree_state(path).backup_differs);
    }

    #[test]
    fn the_worktree_tells_a_rebase_stopped_on_a_conflict() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("facts-rebase");
        commit_file(&repo.0, "shared\n", "root");
        let base = run(&repo.0, &["rev-parse", "--abbrev-ref", "HEAD"]);
        run(&repo.0, &["branch", "task"]);
        commit_file(&repo.0, "base version\n", "base change");
        run(&repo.0, &["checkout", "-q", "task"]);
        commit_file(&repo.0, "task version\n", "task change");
        let _ = std::process::Command::new("git").arg("-C").arg(&repo.0).args(["rebase", "-i", base.trim()]).env("GIT_SEQUENCE_EDITOR", "true").output();

        let stopped = facts().with_worktree_state(repo.0.to_str().unwrap());
        assert!(stopped.rebase_active);
        assert_eq!((stopped.rebase_current, stopped.rebase_total), (Some(1), Some(1)));
        run(&repo.0, &["rebase", "--abort"]);
    }

    #[test]
    fn what_cannot_be_read_counts_as_nothing_to_show() {
        let unread = facts().with_worktree_state("/nowhere/at/all");
        assert!(!unread.backup_differs && !unread.rebase_active);
    }
}
