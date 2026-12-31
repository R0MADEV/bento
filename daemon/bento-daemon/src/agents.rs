//! The daemon's side of the agent registry: it watches what runs in each
//! terminal, keeps the record on disk and, when it starts, reopens the agents
//! that were running. Living here rather than in a client is what makes the
//! app, the CLI and the phone see and resume the same agents.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use bento_core::{OpenOptions, PtyEvent, PtyInfo, PtyManager};
use bento_sessions::{load_records, registry_path, resume_folder, save_records, updated_record, verified_resume_line, AgentRecord};

const PROBE_EVERY: Duration = Duration::from_secs(4);
/// How long a restored shell gets to print its prompt before the resume line is
/// typed anyway.
const SHELL_READY_TIMEOUT: Duration = Duration::from_secs(5);
const AFTER_PROMPT: Duration = Duration::from_millis(150);

fn records() -> &'static Mutex<Vec<AgentRecord>> {
    static RECORDS: OnceLock<Mutex<Vec<AgentRecord>>> = OnceLock::new();
    RECORDS.get_or_init(Mutex::default)
}

/// The agent last seen in a terminal, if it ever ran one.
pub fn of(pty_id: &str) -> Option<AgentRecord> {
    records().lock().ok()?.iter().find(|record| record.pty_id == pty_id).cloned()
}

/// What runs in a terminal as clients are told it (`terminal.agent`): the
/// agent last seen there, its session, account, folder and branch. Read from
/// the record this daemon keeps by probing every few seconds, so a client that
/// asks often costs nothing.
pub fn as_running(record: &AgentRecord) -> serde_json::Value {
    serde_json::json!({
        "agent": record.agent,
        "sessionId": record.session_id,
        "configDir": record.config_dir,
        "cwd": record.cwd,
        "branch": record.branch,
    })
}

/// A terminal as every client lists it: with an agent, the folder and branch
/// are the agent's, not the ones the terminal was born in.
pub fn describe(info: &PtyInfo, manager: &PtyManager) -> serde_json::Value {
    let record = of(&info.id);
    let agent_cwd = record.as_ref().and_then(|record| record.cwd.clone());
    // Working, waiting or idle, and why it calls for the user (`bento_core::activity`).
    let (activity, attention) = manager.activity(&info.id).unwrap_or((bento_core::activity::Activity::Idle, None));
    serde_json::json!({
        "pty_id": info.id,
        "title": info.title,
        "cwd": agent_cwd.unwrap_or_else(|| info.cwd.clone()),
        "agent": record.as_ref().map(|record| record.agent.clone()),
        "branch": record.and_then(|record| record.branch),
        "scope": info.scope,
        "activity": activity,
        "attention": attention,
        // How loud its chip is, by the rule every client paints.
        "tone": bento_core::activity::tone(activity, attention),
    })
}

/// Reopens the agents that were running when the daemon last stopped, each in
/// its own terminal (same id, so a client that remembers it reattaches instead
/// of opening a second one) and on its own session.
pub fn restore(manager: &PtyManager) {
    let Ok(path) = registry_path() else { return };
    let saved = load_records(&path);
    if let Ok(mut current) = records().lock() {
        *current = saved.clone();
    }
    for record in saved {
        let opts = OpenOptions {
            id: Some(record.pty_id.clone()),
            title: Some(record.title.clone()),
            // Where its conversation lives, which `--resume` needs to find it.
            cwd: resume_folder(&record),
            env: crate::worktree_port::with_worktree_port(record.scope.as_deref(), Vec::new()),
            scope: record.scope.clone(),
            ..Default::default()
        };
        let Ok((id, reattached)) = manager.open(opts) else { continue };
        if reattached {
            continue;
        }
        let Some(line) = verified_resume_line(&record) else { continue };
        tokio::spawn(type_when_ready(manager.clone(), id, line));
    }
}

/// Types `line` once the shell has printed its prompt: typed any earlier, a
/// shell that clears its input while starting would lose it.
pub(crate) async fn type_when_ready(manager: PtyManager, id: String, line: String) {
    if let Some(mut output) = manager.subscribe(&id) {
        let first_output = async {
            while let Ok(event) = output.recv().await {
                if matches!(event, PtyEvent::Output(_)) {
                    break;
                }
            }
        };
        let _ = tokio::time::timeout(SHELL_READY_TIMEOUT, first_output).await;
        tokio::time::sleep(AFTER_PROMPT).await;
    }
    let _ = manager.write(&id, &format!("{line}\r"));
}

/// Keeps the registry in step with what the terminals are running.
pub fn watch(manager: PtyManager) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(PROBE_EVERY).await;
            let manager = manager.clone();
            // Off the runtime: it reads the process table and runs lsof and git.
            let _ = tokio::task::spawn_blocking(move || refresh(&manager)).await;
        }
    });
}

/// What each process was last found running (`agent_probe`).
fn probes() -> &'static std::sync::Mutex<crate::agent_probe::ProbeMemo> {
    static PROBES: std::sync::OnceLock<std::sync::Mutex<crate::agent_probe::ProbeMemo>> = std::sync::OnceLock::new();
    PROBES.get_or_init(Default::default)
}

fn refresh(manager: &PtyManager) {
    let Ok(previous) = records().lock().map(|current| current.clone()) else { return };
    // A terminal that is gone (closed, or its shell exited) drops its record.
    let mut next: Vec<AgentRecord> = Vec::new();
    let Ok(mut memo) = probes().lock() else { return };
    let mut alive = Vec::new();
    for pty in &manager.list() {
        let running = manager.foreground_process(&pty.id).and_then(|process| {
            alive.push(process.pid);
            memo.get(process.pid, std::time::Instant::now(), || {
                bento_sessions::running_agent(process.pid, &process.argv, &process.env, process.cwd.clone())
            })
        });
        let before = previous.iter().find(|record| record.pty_id == pty.id);
        let Some(mut record) = updated_record(before, &pty.id, &pty.title, running) else { continue };
        record.branch = record.cwd.as_deref().and_then(|cwd| bento_review::vcs::current_branch(cwd).ok());
        record.scope = pty.scope.clone();
        next.push(record);
    }
    memo.keep_only(&alive);
    drop(memo);
    fill_opencode_sessions(&mut next);
    if next == previous {
        return;
    }
    if let Err(error) = save_to_registry(&next) {
        eprintln!("bento-daemon: could not save the agents: {error}");
    }
    if let Ok(mut current) = records().lock() {
        *current = next;
    }
}

/// When each terminal was first seen running OpenCode, in ms: its session is
/// the one created in its folder since then.
fn first_seen() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static SEEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> = std::sync::OnceLock::new();
    SEEN.get_or_init(Default::default)
}

/// OpenCode says no session id of its own: each record still without one
/// gets the newest created in its folder since it was first seen, not one
/// another agent already has (`bento_sessions::needs_session_lookup`). Every
/// client gets it from here (`terminal.agent`, `as_running`).
fn fill_opencode_sessions(records: &mut [AgentRecord]) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or_default();
    let Ok(mut seen) = first_seen().lock() else { return };
    // Only the terminals still open are remembered.
    seen.retain(|pty_id, _| records.iter().any(|record| &record.pty_id == pty_id));
    let mut claimed = Vec::new();
    for record in records.iter() {
        let Some(id) = &record.session_id else { continue };
        claimed.push(id.clone());
    }
    for record in records.iter_mut() {
        if !bento_sessions::needs_session_lookup(record) {
            seen.remove(&record.pty_id);
            continue;
        }
        let since = *seen.entry(record.pty_id.clone()).or_insert(now.saturating_sub(PROBE_EVERY.as_millis() as u64));
        let Some(cwd) = record.cwd.as_deref() else { continue };
        let Some(found) = bento_sessions::find_opencode_session(cwd, since, &claimed) else { continue };
        claimed.push(found.clone());
        record.session_id = Some(found);
    }
}

fn save_to_registry(records: &[AgentRecord]) -> Result<(), String> {
    let path = registry_path()?;
    save_records(&path, records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_terminal_says_what_it_belongs_to() {
        let docked = PtyInfo { id: "pty-x".into(), title: "t".into(), cwd: "/r/wt".into(), scope: Some("task:/r/wt".into()) };
        let manager = PtyManager::new();
        assert_eq!(describe(&docked, &manager)["scope"], "task:/r/wt");
        assert_eq!(describe(&docked, &manager)["activity"], "idle", "a terminal it does not have is idle");
        let general = PtyInfo { scope: None, ..docked };
        assert!(describe(&general, &manager)["scope"].is_null());
    }

    fn record(agent: &str, session: Option<&str>) -> AgentRecord {
        let mut record = AgentRecord::to_resume(agent, session.map(Into::into), Some("/acc".into()), "/r".into());
        record.pty_id = "pty-1".into();
        record.branch = Some("feat/x".into());
        record
    }

    /// What runs in a terminal is what the daemon last saw there: asking
    /// again only repeated the probe it makes every few seconds anyway.
    #[test]
    fn a_terminal_s_agent_is_told_from_its_record() {
        let told = as_running(&record("opencode", Some("ses_1")));
        assert_eq!(
            told,
            serde_json::json!({ "agent": "opencode", "sessionId": "ses_1", "configDir": "/acc", "cwd": "/r", "branch": "feat/x" })
        );
    }
}
