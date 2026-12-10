//! The plan of an interactive rebase as a client draws it: what each commit is
//! for, what comes out of it, and why it cannot be run as it stands. The
//! desktop kept these rules to itself, and turned a reword into a pause it then
//! looked up by a hash the rebase had already changed: the new title was lost.

use std::path::Path;

use bento_core::scripts::shell_quote;
use serde::{Deserialize, Serialize};

use crate::vcs::{git_cmd, resolve_git_dir};

/// Where the messages of a running plan's rewords wait, inside the task's git
/// folder: a pause can last longer than the app that started it.
const MESSAGES: &str = "bento-reword";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "lowercase")]
pub enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct PlannedCommit {
    pub action: RebaseAction,
    pub hash: String,
    /// A reword's new title; the commit keeps the rest of its message.
    #[serde(default)]
    pub new_title: Option<String>,
}

/// Why a plan cannot be run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RebaseWarning {
    /// A fixup or squash with no commit before it to go into.
    NoTarget { hash: String },
    DropsEverything,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct RebasePreview {
    pub resulting: u32,
    pub combined: u32,
    pub dropped: u32,
    pub edited: u32,
    /// The commit each one goes into, by position; none for those that stay.
    pub targets: Vec<Option<String>>,
    pub warnings: Vec<RebaseWarning>,
}

pub fn preview(plan: &[PlannedCommit]) -> RebasePreview {
    let mut seen = RebasePreview::default();
    // The last commit that stays: what a fixup or squash after it goes into.
    let mut kept: Option<&str> = None;
    for commit in plan {
        let mut target = None;
        match commit.action {
            RebaseAction::Drop => seen.dropped += 1,
            RebaseAction::Squash | RebaseAction::Fixup => {
                seen.combined += 1;
                target = kept.map(str::to_string);
                if target.is_none() {
                    seen.warnings.push(RebaseWarning::NoTarget { hash: commit.hash.clone() });
                }
            }
            RebaseAction::Pick | RebaseAction::Reword | RebaseAction::Edit => {
                seen.resulting += 1;
                kept = Some(&commit.hash);
                if commit.action != RebaseAction::Pick {
                    seen.edited += 1;
                }
            }
        }
        seen.targets.push(target);
    }
    if seen.dropped as usize == plan.len() {
        seen.warnings.push(RebaseWarning::DropsEverything);
    }
    seen
}

/// Runs the plan onto `origin/<base>`. As [`crate::rebase::start`], Ok when git
/// stops at an `edit` or a conflict: `rebase::status` says so.
pub fn start(cwd: &str, base: &str, plan: &[PlannedCommit]) -> Result<(), String> {
    if let Some(warning) = preview(plan).warnings.first() {
        return Err(refusal(warning));
    }
    let mut asked = Vec::new();
    for commit in plan {
        asked.push(instruction(commit));
    }
    let target = crate::rebase::checked_target(cwd, base, &asked)?;

    let messages = resolve_git_dir(cwd).join(MESSAGES);
    let _ = std::fs::remove_dir_all(&messages);
    let mut todo = Vec::new();
    for (commit, line) in plan.iter().zip(asked) {
        todo.push(line);
        if let Some(title) = title_of(commit) {
            todo.push(retitle(cwd, &messages, &commit.hash, title)?);
        }
    }
    let ran = crate::rebase::run_todo(cwd, &target, &todo);
    let is_paused = resolve_git_dir(cwd).join("rebase-merge").exists();
    if !is_paused {
        let _ = std::fs::remove_dir_all(&messages);
    }
    ran
}

fn refusal(warning: &RebaseWarning) -> String {
    match warning {
        RebaseWarning::NoTarget { hash } => format!("{hash} has no earlier commit to go into"),
        RebaseWarning::DropsEverything => "the plan would drop every commit".into(),
    }
}

/// The line git reads for a commit. A reword is picked and retitled right
/// after ([`retitle`]): git's own would ask an editor for the message.
fn instruction(commit: &PlannedCommit) -> String {
    let action = match commit.action {
        RebaseAction::Pick | RebaseAction::Reword => "pick",
        RebaseAction::Edit => "edit",
        RebaseAction::Squash => "squash",
        RebaseAction::Fixup => "fixup",
        RebaseAction::Drop => "drop",
    };
    format!("{action} {}", commit.hash)
}

/// The title a reword asks for; none when it was left blank.
fn title_of(commit: &PlannedCommit) -> Option<&str> {
    if commit.action != RebaseAction::Reword {
        return None;
    }
    commit.new_title.as_deref().map(str::trim).filter(|title| !title.is_empty())
}

/// The line that gives the commit just picked its new title. The message goes
/// through a file, so nothing typed in it is ever read as a command.
fn retitle(cwd: &str, messages: &Path, hash: &str, title: &str) -> Result<String, String> {
    let body = git_cmd(cwd, &["log", "-1", "--format=%b", hash])?;
    let message = format!("{title}\n\n{}", body.trim_end());
    std::fs::create_dir_all(messages).map_err(|e| e.to_string())?;
    let file = messages.join(hash);
    std::fs::write(&file, message).map_err(|e| e.to_string())?;
    // Git runs it in a POSIX shell, on Windows too.
    let path = file.to_string_lossy().replace('\\', "/");
    Ok(format!("exec git commit --amend --quiet --allow-empty -F {}", shell_quote(&path)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use RebaseAction::*;

    fn step(action: RebaseAction, hash: &str) -> PlannedCommit {
        PlannedCommit { action, hash: hash.into(), new_title: None }
    }

    fn reword(hash: &str, title: &str) -> PlannedCommit {
        PlannedCommit { action: Reword, hash: hash.into(), new_title: Some(title.into()) }
    }

    #[test]
    fn it_counts_what_comes_out_and_where_each_one_goes() {
        let seen = preview(&[step(Pick, "a"), step(Fixup, "b"), step(Squash, "c"), step(Reword, "d"), step(Drop, "e"), step(Fixup, "f")]);
        assert_eq!((seen.resulting, seen.combined, seen.dropped, seen.edited), (2, 3, 1, 1));
        let into = |hash: &str| Some(hash.to_string());
        assert_eq!(seen.targets, [None, into("a"), into("a"), None, None, into("d")], "past the dropped one and the other fixups");
        assert!(seen.warnings.is_empty());
    }

    #[test]
    fn it_warns_of_what_git_would_refuse() {
        let no_target = |hash: &str| RebaseWarning::NoTarget { hash: hash.into() };
        assert_eq!(preview(&[step(Drop, "a"), step(Fixup, "b"), step(Pick, "c")]).warnings, [no_target("b")]);
        assert_eq!(preview(&[step(Drop, "a"), step(Drop, "b")]).warnings, [RebaseWarning::DropsEverything]);
    }

    /// A task two commits ahead of a base that has moved on since.
    fn task_behind_its_base(name: &str) -> (TestRepo, Vec<String>) {
        let repo = repo(name);
        commit_file(&repo.0, "root\n", "root");
        run(&repo.0, &["branch", "-M", "task"]);
        run(&repo.0, &["checkout", "-qb", "base"]);
        std::fs::write(repo.0.join("base.txt"), "moved on\n").unwrap();
        run(&repo.0, &["add", "-A"]);
        run(&repo.0, &["commit", "-qm", "base moved on"]);
        run(&repo.0, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        run(&repo.0, &["checkout", "-q", "task"]);
        for name in ["one", "two"] {
            std::fs::write(repo.0.join(name), name).unwrap();
            run(&repo.0, &["add", "-A"]);
            run(&repo.0, &["commit", "-qm", name, "-m", &format!("Why {name}.")]);
        }
        let hashes = run(&repo.0, &["rev-list", "--reverse", "-2", "HEAD"]);
        let hashes = hashes.lines().map(String::from).collect();
        (repo, hashes)
    }

    #[test]
    fn every_reword_gets_its_title_and_keeps_its_body() {
        let (repo, commits) = task_behind_its_base("reword-all");
        let cwd = repo.0.to_str().unwrap();
        start(cwd, "main", &[reword(&commits[0], "feat: it's $(one)"), reword(&commits[1], "feat: two")]).unwrap();

        assert!(!crate::rebase::status(cwd).unwrap().active, "nothing to stop for");
        let messages = run(&repo.0, &["log", "-2", "--reverse", "--format=%s|%b"]);
        assert_eq!(messages.split_whitespace().collect::<Vec<_>>().join(" "), "feat: it's $(one)|Why one. feat: two|Why two.");
    }

    #[test]
    fn a_reword_after_a_pause_still_gets_its_title() {
        let (repo, commits) = task_behind_its_base("reword-paused");
        let cwd = repo.0.to_str().unwrap();
        start(cwd, "main", &[step(Edit, &commits[0]), reword(&commits[1], "feat: two")]).unwrap();
        assert!(crate::rebase::status(cwd).unwrap().active);

        crate::rebase::continue_rebase(cwd).unwrap();
        assert_eq!(run(&repo.0, &["log", "-1", "--format=%s"]).trim(), "feat: two");
    }

    #[test]
    fn a_reword_left_as_it_was_changes_nothing() {
        let (repo, commits) = task_behind_its_base("reword-blank");
        start(repo.0.to_str().unwrap(), "main", &[reword(&commits[0], "  "), step(Pick, &commits[1])]).unwrap();
        assert_eq!(run(&repo.0, &["log", "-2", "--format=%s"]), "two\none\n");
        assert!(repo.0.join("base.txt").exists(), "and it is on top of the base");
    }

    #[test]
    fn a_plan_git_would_refuse_does_not_start() {
        let (repo, commits) = task_behind_its_base("refused");
        let cwd = repo.0.to_str().unwrap();
        let before = run(&repo.0, &["rev-parse", "HEAD"]);
        assert!(start(cwd, "main", &[step(Fixup, &commits[0]), step(Pick, &commits[1])]).is_err());
        assert!(start(cwd, "main", &[step(Drop, &commits[0]), step(Drop, &commits[1])]).is_err());
        assert!(start(cwd, "main", &[reword("0000000000", "x")]).is_err(), "not one of the task's");
        assert_eq!(run(&repo.0, &["rev-parse", "HEAD"]), before);
    }
}
