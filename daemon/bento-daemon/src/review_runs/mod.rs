//! The reviews the daemon runs on everyone's behalf. A review belongs to the
//! daemon, not to the client that launched it: closing the CLI, the desktop
//! or the phone leaves it running, and any of them can list it, follow it
//! from its first line, stop it or launch it again. Only a few run at once
//! in the background; the rest wait their turn. One done in terminals
//! (`terminal`) runs at once: the person is there, driving it.

mod groups;
mod registry;
mod store;
mod terminal;

use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::json;
use tokio::sync::{broadcast, mpsc, Semaphore};

use registry::Registry;
pub(crate) use registry::{Follow, RunInfo, RunState, Spec, Started};

/// Reviews running at once. Each is several agents, minutes long and billed:
/// launching ten should queue them, not run ten.
pub(crate) const MAX_RUNNING: usize = 3;

fn state() -> &'static Mutex<Registry> {
    static STATE: OnceLock<Mutex<Registry>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Registry::restored(store::load())))
}

fn registry() -> MutexGuard<'static, Registry> {
    state().lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn seats() -> &'static Semaphore {
    static SEATS: OnceLock<Semaphore> = OnceLock::new();
    SEATS.get_or_init(|| Semaphore::new(MAX_RUNNING))
}

fn changes() -> &'static broadcast::Sender<String> {
    static CHANGES: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    CHANGES.get_or_init(|| broadcast::channel(256).0)
}

fn now_ms() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// The daemon's terminals, for the reviews done in them.
fn manager_cell() -> &'static OnceLock<bento_core::PtyManager> {
    static MANAGER: OnceLock<bento_core::PtyManager> = OnceLock::new();
    &MANAGER
}

fn keep_manager(manager: bento_core::PtyManager) {
    let _ = manager_cell().set(manager);
}

/// Loads what the last daemon left, before anyone asks, and removes the
/// checkouts of the reviews it was running when it died: nobody else will.
/// Those in terminals outlived it, so they are watched again.
pub(crate) fn restore(manager: bento_core::PtyManager) {
    keep_manager(manager.clone());
    let _ = state();
    std::thread::spawn(|| bento_review::orphans::release_orphans(&bento_core::running_pids()));
    for info in list(None) {
        let is_watched = info.in_terminal && info.state == RunState::Running;
        if is_watched {
            tokio::spawn(terminal::watch(info.id, manager.clone()));
        }
    }
}

/// Held while the list is written: two writes at once would share the file
/// they write beside, and an older list could land after a newer one.
fn saving() -> MutexGuard<'static, ()> {
    static SAVING: Mutex<()> = Mutex::new(());
    SAVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Kept on disk and told to every client listening: the list moved.
fn changed() {
    {
        let _saving = saving();
        let saved = registry().saved();
        store::save(&saved);
    }
    let overview = overview();
    let _ = changes().send(json!({ "event": "review.runs", "runs": list(None), "groups": overview.groups, "summary": overview.summary }).to_string());
}

/// Launches `spec`, or gives the same review already on its way. One in
/// terminals has them open by the time this returns: its task and its
/// terminals are in `info`, for the client to show them at once.
pub(crate) fn start(spec: Spec) -> Started {
    let in_terminal = spec.in_terminal;
    let started = registry().start(spec, bento_review::checkpoints::new_run_id(), now_ms());
    if !started.fresh {
        return started;
    }
    changed();
    match in_terminal {
        // Reads git and writes the briefs: this worker blocks, not the others.
        true => tokio::task::block_in_place(|| open_in_terminals(&started.id)),
        false => {
            tokio::spawn(drive(started.id.clone()));
        }
    }
    started
}

/// Opens review `id` in terminals of its task and watches it. A failure
/// (no such branch, nothing to review) ends it, saying why.
fn open_in_terminals(id: &str) {
    let Some(spec) = registry().spec(id) else { return };
    if !registry().begin(id) {
        return;
    }
    registry().record(id, bento_review::stream::run_line(id));
    let Some(manager) = manager_cell().get().cloned() else {
        fail(id, "el daemon no tiene terminales");
        return;
    };
    match terminal::open(id, &spec, &manager) {
        Ok((task, opened)) => {
            registry().placed(id, task, opened);
            changed();
            tokio::spawn(terminal::watch(id.to_string(), manager));
        }
        Err(reason) => fail(id, &reason),
    }
}

fn fail(id: &str, reason: &str) {
    registry().record(id, format!("[ERROR] {reason}"));
    end(id, RunState::Failed, None);
}

/// Every review by project, as Tasks lists the tasks (`groups`).
pub(crate) fn groups() -> Vec<groups::Group> {
    let projects = bento_core::task_repos::list().unwrap_or_default();
    let mut rows = Vec::new();
    for info in list(None) {
        let activity = activity_of(&info);
        rows.push(groups::Row::of(info, activity));
    }
    groups::grouped(&projects, rows)
}

/// The reviews by project and their sums, as every client paints them.
pub(crate) fn overview() -> groups::Overview {
    let groups = groups();
    let summary = groups::summary(&groups);
    groups::Overview { groups, summary }
}

/// What its agents' terminals are doing, the first open one's.
fn activity_of(info: &RunInfo) -> Option<String> {
    let manager = manager_cell().get()?;
    for terminal in &info.terminals {
        let Some((activity, _)) = manager.activity(terminal) else { continue };
        let named = serde_json::to_value(activity).ok()?;
        return named.as_str().map(String::from);
    }
    None
}

pub(crate) fn info(id: &str) -> Option<RunInfo> {
    registry().info(id)
}

fn is_cancelled(id: &str) -> bool {
    registry().token(id).is_some_and(|token| token.is_cancelled())
}

/// Ends review `id`, its document said first to whoever follows it.
fn end(id: &str, state: RunState, document: Option<String>) {
    if let Some(document) = document {
        registry().record(id, bento_review::stream::document_line(&document));
    }
    registry().finish(id, state, now_ms());
    changed();
}

fn reported(id: &str, written: usize, total: usize) {
    let moved = registry().reported(id, written, total);
    if moved {
        changed();
    }
}

/// The same review again: after it failed, was stopped or interrupted.
pub(crate) fn relaunch(id: &str) -> Option<Started> {
    let spec = registry().spec(id)?;
    Some(start(spec))
}

pub(crate) fn cancel(id: &str) -> bool {
    let found = registry().cancel(id, now_ms());
    if found {
        changed();
    }
    found
}

pub(crate) fn dismiss(id: &str) -> bool {
    let removed = registry().dismiss(id);
    if removed {
        changed();
    }
    removed
}

pub(crate) fn list(cwd: Option<&str>) -> Vec<RunInfo> {
    registry().list(cwd)
}

/// Review `id` from its first line. A finished one whose lines were lost
/// with a restart (they live in memory) gets its report from where it was
/// filed, so it never reads as a review that left none.
pub(crate) fn follow(id: &str) -> Option<Follow> {
    let mut follow = registry().follow(id)?;
    if follow.live.is_none() {
        let filed = info(id).and_then(|info| filed_document(&info));
        follow.replay = with_filed_document(std::mem::take(&mut follow.replay), filed);
    }
    Some(follow)
}

/// Deletes review `id`'s report everywhere it is: filed in the history, in
/// its task's `.bento-review/`, and in what it replays. The review and its
/// terminal stay: what is left is the conversation with the agent.
pub(crate) fn forget_report(id: &str) -> bool {
    let Some(info) = info(id) else { return false };
    // Its agent would only write it again, or have it rescued from its chat.
    if info.state.is_live() {
        return false;
    }
    let _ = bento_review::checkpoints::delete_run(&info.cwd, id);
    if let Some(task) = &info.task {
        for index in 0..terminal::agents_of(&info.agents).len() {
            let report = std::path::Path::new(task).join(bento_review::review_task::report_file(id, index));
            let _ = std::fs::remove_file(report);
        }
    }
    let forgotten = registry().forget_document(id);
    changed();
    forgotten
}

/// The report filed under review `info`, if it was.
fn filed_document(info: &RunInfo) -> Option<String> {
    let checkpoint = bento_review::checkpoints::for_question(&info.cwd, info.branch.as_deref(), Some(&info.id))?;
    let has_text = !checkpoint.content.trim().is_empty();
    has_text.then_some(checkpoint.content)
}

/// `replay`, ending with the filed report when it has none of its own.
fn with_filed_document(mut replay: Vec<String>, filed: Option<String>) -> Vec<String> {
    let has_document = replay.iter().any(|line| bento_review::stream::is_document_line(line));
    if has_document {
        return replay;
    }
    if let Some(document) = filed {
        replay.push(bento_review::stream::document_line(&document));
    }
    replay
}

/// How a run ended, from what was asked of it and what it said.
fn outcome(cancelled: bool, finished: bool) -> RunState {
    if cancelled {
        return RunState::Cancelled;
    }
    if finished {
        return RunState::Done;
    }
    RunState::Failed
}

/// Waits for a seat, runs the review and keeps every line it says.
async fn drive(id: String) {
    let Ok(_seat) = seats().acquire().await else { return };
    if !registry().begin(&id) {
        return;
    }
    changed();
    // One lock at a time: both in one statement would hold the first while
    // taking the second, and this lock is not reentrant.
    let Some(spec) = registry().spec(&id) else { return };
    let Some(cancel) = registry().token(&id) else { return };
    let (tx, mut rx) = mpsc::channel::<String>(64);
    let running = tokio::spawn(crate::remote::review::run_review_as(id.clone(), spec, cancel.clone(), tx));
    let mut finished = false;
    while let Some(line) = rx.recv().await {
        finished = finished || line == bento_review::stream::DONE;
        let moved = registry().record(&id, line);
        if moved {
            changed();
        }
    }
    let _ = running.await;
    registry().finish(&id, outcome(cancel.is_cancelled(), finished), now_ms());
    changed();
}

/// Every line a followed review said, then each new one until it ends,
/// without the end marker: each interface says that its own way.
pub(crate) struct Lines {
    replay: std::vec::IntoIter<String>,
    live: Option<broadcast::Receiver<String>>,
}

impl Lines {
    pub(crate) fn of(follow: Follow) -> Lines {
        Lines { replay: follow.replay.into_iter(), live: follow.live }
    }

    pub(crate) async fn next(&mut self) -> Option<String> {
        for line in self.replay.by_ref() {
            if line != bento_review::stream::DONE {
                return Some(line);
            }
        }
        let live = self.live.as_mut()?;
        loop {
            let line = match live.recv().await {
                Ok(line) => line,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            };
            if line != bento_review::stream::DONE {
                return Some(line);
            }
        }
    }
}

/// Sends `out` the whole list each time it changes, until the client goes.
pub(crate) fn subscribe(out: mpsc::UnboundedSender<String>) -> tokio::task::JoinHandle<()> {
    let mut heard = changes().subscribe();
    tokio::spawn(async move {
        loop {
            let event = match heard.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if out.send(event).is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After a restart a finished review is listed again but has no lines:
    /// the desktop said "this review left no report" over one that had.
    #[test]
    fn a_finished_review_that_lost_its_lines_is_replayed_with_its_filed_report() {
        let replay = with_filed_document(Vec::new(), Some("# Informe".into()));
        assert_eq!(replay, ["[DOCUMENT]\n# Informe"]);
        let kept = with_filed_document(vec!["[RUN:1]".into(), "[DOCUMENT]\n# Vivo".into()], Some("# Archivado".into()));
        assert_eq!(kept, ["[RUN:1]", "[DOCUMENT]\n# Vivo"], "one it still has is not doubled");
        assert!(with_filed_document(Vec::new(), None).is_empty());
    }

    #[test]
    fn a_run_is_done_only_when_it_finished_and_was_not_stopped() {
        assert_eq!(outcome(false, true), RunState::Done);
        assert_eq!(outcome(true, true), RunState::Cancelled, "stopped, even if the end came after");
        assert_eq!(outcome(false, false), RunState::Failed);
    }
}
