//! A review done by agents in terminals, as a task's agents work: in the
//! task of the branch reviewed, one terminal per agent, each starting on its
//! brief. The daemon watches for their reports, files the review once all
//! are written, and leaves the terminals open: the review goes on there as
//! a conversation, a fix included.

use std::time::Duration;

use bento_core::{task_scope, OpenOptions, PtyManager};
use bento_review::review_task;

use super::registry::{RunInfo, RunState, Spec};

/// How often the reports and the terminals are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// The id of agent `index`'s terminal: fixed, so a client can open it by name.
pub(super) fn pty_id(run: &str, index: usize) -> String {
    format!("pty-review-{run}-{index}")
}

/// The agents asked for, or Claude alone.
pub(super) fn agents_of(raw: &str) -> Vec<String> {
    let agents = bento_review::engine::parse_agents(raw);
    if agents.is_empty() {
        return vec!["claude".to_string()];
    }
    agents
}

/// The task and the prompt. Both read git: callers are off the async workers.
fn prepare(spec: &Spec) -> Result<(String, String), String> {
    let branch = spec.branch.as_deref();
    let task = review_task::ensure_task(&spec.cwd, branch)?;
    let context = bento_review::author_context::for_run(&spec.cwd, branch, spec.context.clone());
    let prompt = bento_review::engine::prompt_for(&spec.cwd, &spec.base, branch, &context)?;
    Ok((task, prompt))
}

/// Opens review `id`: its task, a brief and a terminal per agent, each
/// starting its agent once the shell is ready. Gives the task and the
/// terminals. Blocks on git: call it off the async workers.
pub(super) fn open(id: &str, spec: &Spec, manager: &PtyManager) -> Result<(String, Vec<String>), String> {
    let (task, prompt) = prepare(spec)?;
    let mut terminals = Vec::new();
    for (index, agent) in agents_of(&spec.agents).iter().enumerate() {
        match open_agent(id, &task, &prompt, index, agent, manager) {
            Ok(pty) => terminals.push(pty),
            Err(reason) => {
                close_all(manager, &terminals);
                return Err(reason);
            }
        }
    }
    Ok((task, terminals))
}

/// Agent `index`'s brief and terminal, its agent typed in once the shell is up.
fn open_agent(id: &str, task: &str, prompt: &str, index: usize, agent: &str, manager: &PtyManager) -> Result<String, String> {
    review_task::write_brief(task, id, index, prompt)?;
    let options = OpenOptions {
        id: Some(pty_id(id, index)),
        title: Some(format!("Review · {agent}")),
        cwd: Some(task.to_string()),
        scope: Some(task_scope(task)),
        ..OpenOptions::default()
    };
    let (pty, _) = manager.open(options)?;
    let line = review_task::opening_line(agent, id, index);
    tokio::spawn(crate::agents::type_when_ready(manager.clone(), pty.clone(), line));
    Ok(pty)
}

fn close_all(manager: &PtyManager, terminals: &[String]) {
    for terminal in terminals {
        let _ = manager.close(terminal);
    }
}

/// Whether the agent of a terminal is done with its turn: waiting on the
/// person, or idle once that has lasted.
pub(super) fn has_stopped(activity: Option<bento_core::activity::Activity>) -> bool {
    matches!(activity, Some(bento_core::activity::Activity::Waiting | bento_core::activity::Activity::Idle))
}

/// Saves for agent `index` the report it said but did not save: once its
/// agent has stopped, its last answer, read from its session, is
/// the report if it reads like one. Agents told to save it sometimes only
/// wrote it in the chat, and the review then never ended.
fn rescue_report(info: &RunInfo, task: &str, index: usize, manager: &PtyManager) -> bool {
    let Some(terminal) = info.terminals.get(index) else { return false };
    let activity = manager.activity(terminal).map(|(activity, _)| activity);
    if !has_stopped(activity) {
        return false;
    }
    let Some(record) = crate::agents::of(terminal) else { return false };
    let Some(session) = record.session_id.as_deref() else { return false };
    let Some(answer) = bento_sessions::last_answer(&record.agent, session, record.config_dir.as_deref()) else { return false };
    if !review_task::is_report(&answer) {
        return false;
    }
    let path = std::path::Path::new(task).join(review_task::report_file(&info.id, index));
    std::fs::write(path, answer).is_ok()
}

/// What the reports say so far: each agent's, in order, None until written.
fn reports_of(info: &RunInfo, task: &str) -> Vec<(String, Option<String>)> {
    let mut reports = Vec::new();
    for (index, agent) in agents_of(&info.agents).into_iter().enumerate() {
        reports.push((agent, review_task::read_report(task, &info.id, index)));
    }
    reports
}

/// The review as one document, with the reports there are.
fn document_of(info: &RunInfo, task: &str, reports: &[(String, Option<String>)]) -> String {
    let mut runs = Vec::new();
    for (agent, report) in reports {
        let error = match report {
            Some(_) => None,
            None => Some("no escribió su informe".to_string()),
        };
        runs.push(bento_review::report::ReviewRun { label: agent.clone(), agent: Some(agent.clone()), session_id: None, report: report.clone(), error });
    }
    let commit = bento_review::worktree::git_output(std::path::Path::new(task), &["rev-parse", "HEAD"]).unwrap_or_default();
    let meta = bento_review::report::ReviewDocumentMeta {
        branch: info.branch.clone().unwrap_or_else(|| "cambios sin commitear".to_string()),
        base: info.base.clone(),
        commit: commit.trim().to_string(),
        compare_agents: reports.len() > 1,
        fallback_agent_label: info.agents.clone(),
    };
    bento_review::report::build_document(&meta, &runs)
}

/// Files the document under the branch, as a review in the background is.
fn file(info: &RunInfo, document: &str) {
    let checkpoint = crate::remote::review::Checkpoint {
        cwd: info.cwd.clone(),
        base: info.base.clone(),
        content: document.to_string(),
        saved_at: crate::remote::review::now_iso8601(),
        session_id: None,
        session_agent: None,
        branch: info.branch.clone(),
        commit: None,
        run_id: Some(info.id.clone()), project: None,
    };
    let _ = crate::remote::review::save_checkpoint(&checkpoint);
}

/// How a look at a review in terminals ends, if it does.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// Still being written.
    Going { written: usize, total: usize },
    /// Every report is there.
    Written,
    /// Its terminals are gone and some report never came.
    Abandoned,
}

/// What the reports and the terminals say about a review.
pub(super) fn look(reports: &[(String, Option<String>)], any_terminal_open: bool) -> Look {
    let mut written = 0;
    for (_, report) in reports {
        if report.is_some() {
            written += 1;
        }
    }
    let total = reports.len();
    if written == total {
        return Look::Written;
    }
    if !any_terminal_open {
        return Look::Abandoned;
    }
    Look::Going { written, total }
}

fn any_open(manager: &PtyManager, terminals: &[String]) -> bool {
    let open = manager.list();
    for info in &open {
        if terminals.contains(&info.id) {
            return true;
        }
    }
    false
}

/// Watches review `id` until its reports are written, its terminals are
/// closed without them, or it is stopped, which closes its terminals. Each
/// look reads files and sessions, so it is done off the async workers.
pub(super) async fn watch(id: String, manager: PtyManager) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let (id, manager) = (id.clone(), manager.clone());
        let keeps_going = tokio::task::spawn_blocking(move || look_once(&id, &manager)).await;
        if !matches!(keeps_going, Ok(true)) {
            return;
        }
    }
}

/// One look at review `id`: whether to look again.
fn look_once(id: &str, manager: &PtyManager) -> bool {
    let Some(info) = super::info(id) else { return false };
    if info.state != RunState::Running {
        return false;
    }
    let Some(task) = info.task.clone() else { return false };
    if super::is_cancelled(id) {
        close_all(manager, &info.terminals);
        super::end(id, RunState::Cancelled, None);
        return false;
    }
    let reports = reports_with_rescued(&info, &task, manager);
    let ended = match look(&reports, any_open(manager, &info.terminals)) {
        Look::Going { written, total } => {
            super::reported(id, written, total);
            return true;
        }
        Look::Written => RunState::Done,
        Look::Abandoned => RunState::Failed,
    };
    let document = document_of(&info, &task, &reports);
    file(&info, &document);
    super::end(id, ended, Some(document));
    false
}

/// The reports, with those said in the chat but not saved taken from there.
fn reports_with_rescued(info: &RunInfo, task: &str, manager: &PtyManager) -> Vec<(String, Option<String>)> {
    let reports = reports_of(info, task);
    let mut rescued = false;
    for (index, (_, report)) in reports.iter().enumerate() {
        if report.is_some() {
            continue;
        }
        rescued |= rescue_report(info, task, index, manager);
    }
    if !rescued {
        return reports;
    }
    reports_of(info, task)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reports(written: &[bool]) -> Vec<(String, Option<String>)> {
        let mut reports = Vec::new();
        for (index, is_written) in written.iter().enumerate() {
            let report = is_written.then(|| format!("informe {index}"));
            reports.push((format!("agente{index}"), report));
        }
        reports
    }

    #[test]
    fn a_review_is_done_once_every_agent_has_written_its_report() {
        assert_eq!(look(&reports(&[true, true]), true), Look::Written);
        assert_eq!(look(&reports(&[true, true]), false), Look::Written, "even with the terminals closed");
    }

    #[test]
    fn a_review_goes_on_while_a_report_is_missing_and_its_terminal_is_open() {
        assert_eq!(look(&reports(&[true, false]), true), Look::Going { written: 1, total: 2 });
    }

    #[test]
    fn a_review_whose_terminals_closed_without_every_report_is_abandoned() {
        assert_eq!(look(&reports(&[true, false]), false), Look::Abandoned);
    }

    /// It waits on the person right after, and is idle a while later: an
    /// agent found idle had finished too, and its review never ended.
    #[test]
    fn an_agent_that_is_not_at_work_has_stopped_whether_waiting_or_idle() {
        use bento_core::activity::Activity;
        assert!(has_stopped(Some(Activity::Waiting)));
        assert!(has_stopped(Some(Activity::Idle)));
        assert!(!has_stopped(Some(Activity::Working)));
        assert!(!has_stopped(None), "a terminal that is gone says nothing");
    }

    #[test]
    fn each_agent_has_its_own_terminal_by_name() {
        assert_eq!(pty_id("17", 0), "pty-review-17-0");
        assert_ne!(pty_id("17", 0), pty_id("17", 1));
    }

    #[test]
    fn without_agents_it_is_claude() {
        assert_eq!(agents_of(""), ["claude"]);
        assert_eq!(agents_of("codex,claude"), ["codex", "claude"]);
    }
}
