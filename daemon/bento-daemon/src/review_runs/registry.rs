//! The reviews the daemon runs, or ran a while ago: what each one compares,
//! where it is, and every line it has said, so a client that arrives late
//! (or comes back after closing) hears it from the start. The state is
//! decided here and only here: clients paint what `list` and `follow` give.

use std::collections::VecDeque;

use bento_review::engine::CancelToken;
use bento_review::stream::{parse_stream_line, StreamLine};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

/// Finished reviews kept in the list; older ones live on in the history.
const KEPT_FINISHED: usize = 20;
/// What one review keeps to replay, at most. A finished document replaces
/// the text before it, so this only bites a run that never finishes.
const REPLAY_CAP: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RunState {
    /// Waiting for a free seat: only a few run at once.
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
    /// The daemon stopped under it; it can be launched again.
    Interrupted,
}

impl RunState {
    pub(crate) fn is_live(self) -> bool {
        matches!(self, RunState::Queued | RunState::Running)
    }
}

/// What a review compares and with whom: also what launching it again needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Spec {
    pub(crate) cwd: String,
    pub(crate) base: String,
    pub(crate) branch: Option<String>,
    pub(crate) context: Option<String>,
    pub(crate) agents: String,
    /// Done by agents in terminals of the branch's task, where it can go on
    /// as a conversation, rather than in the background.
    #[serde(default)]
    pub(crate) in_terminal: bool,
}

impl Spec {
    /// Two runs of this are the same review: same code, same agents, same way.
    fn same_review(&self, other: &Spec) -> bool {
        let same_code = self.cwd == other.cwd && self.base == other.base && self.branch == other.branch;
        same_code && self.agents == other.agents && self.in_terminal == other.in_terminal
    }
}

/// The stage running now: which of how many, and the agent on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stage {
    pub(crate) index: usize,
    pub(crate) total: usize,
    pub(crate) agent: String,
}

/// One review as every client lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunInfo {
    pub(crate) id: String,
    pub(crate) cwd: String,
    pub(crate) base: String,
    pub(crate) branch: Option<String>,
    pub(crate) agents: String,
    pub(crate) state: RunState,
    pub(crate) stage: Option<Stage>,
    /// In the final verification pass.
    pub(crate) synthesis: bool,
    pub(crate) error: Option<String>,
    pub(crate) started_at: u64,
    pub(crate) ended_at: Option<u64>,
    #[serde(default)]
    pub(crate) in_terminal: bool,
    /// The task it is done in and its agents' terminals, once open.
    #[serde(default)]
    pub(crate) task: Option<String>,
    #[serde(default)]
    pub(crate) terminals: Vec<String>,
}

/// What is kept on disk: enough to list it after a restart and launch it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub(crate) info: RunInfo,
    pub(crate) context: Option<String>,
}

struct Run {
    info: RunInfo,
    context: Option<String>,
    lines: VecDeque<String>,
    bytes: usize,
    /// Present while it runs; dropping it is how followers hear the end.
    live: Option<broadcast::Sender<String>>,
    cancel: CancelToken,
}

impl Run {
    fn spec(&self) -> Spec {
        Spec {
            cwd: self.info.cwd.clone(),
            base: self.info.base.clone(),
            branch: self.info.branch.clone(),
            context: self.context.clone(),
            agents: self.info.agents.clone(),
            in_terminal: self.info.in_terminal,
        }
    }

    fn keep(&mut self, line: String) {
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.bytes > REPLAY_CAP && self.lines.len() > 1 {
            let dropped = self.lines.remove(1).unwrap_or_default();
            self.bytes -= dropped.len();
        }
    }

    /// The document stands for the text and the tools before it: only the
    /// markers (the run, the session, the stages) are still worth replaying.
    fn forget_superseded(&mut self) {
        self.retain_lines(|line| matches!(parse_stream_line(line), StreamLine::Run(_) | StreamLine::Session { .. } | StreamLine::Batch { .. } | StreamLine::Synthesis));
    }

    /// Keeps only the lines `keeps` wants, counting their bytes again.
    fn retain_lines(&mut self, keeps: impl Fn(&str) -> bool) {
        self.lines.retain(|line| keeps(line));
        let mut bytes = 0;
        for line in &self.lines {
            bytes += line.len();
        }
        self.bytes = bytes;
    }
}

/// What `start` did: the review asked for, new or already running.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Started {
    pub(crate) id: String,
    pub(crate) fresh: bool,
}

/// What a client following a review gets: all it said so far, then the rest
/// as it comes, if it still runs.
pub(crate) struct Follow {
    pub(crate) replay: Vec<String>,
    pub(crate) live: Option<broadcast::Receiver<String>>,
}

#[derive(Default)]
pub(crate) struct Registry {
    runs: Vec<Run>,
}

impl Registry {
    /// Back from disk: what was running in the background when the daemon
    /// stopped did not finish. One in terminals may have: they outlive the
    /// daemon, so it is still running until they say otherwise.
    pub(crate) fn restored(saved: Vec<Saved>) -> Self {
        let mut runs = Vec::new();
        for Saved { mut info, context } in saved {
            let outlived_the_daemon = info.in_terminal && info.state == RunState::Running && info.task.is_some();
            let was_cut = info.state.is_live() && !outlived_the_daemon;
            if was_cut {
                info.state = RunState::Interrupted;
            }
            runs.push(Run { info, context, lines: VecDeque::new(), bytes: 0, live: None, cancel: CancelToken::default() });
        }
        Registry { runs }
    }

    pub(crate) fn saved(&self) -> Vec<Saved> {
        let mut saved = Vec::new();
        for run in &self.runs {
            saved.push(Saved { info: run.info.clone(), context: run.context.clone() });
        }
        saved
    }

    fn find(&self, id: &str) -> Option<&Run> {
        self.runs.iter().find(|run| run.info.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Run> {
        self.runs.iter_mut().find(|run| run.info.id == id)
    }

    /// Queues `spec` under `id`, unless the same review is already on its
    /// way: then that one is the answer, and the agents are not paid twice.
    pub(crate) fn start(&mut self, spec: Spec, id: String, now: u64) -> Started {
        for run in &self.runs {
            let is_the_same = run.info.state.is_live() && run.spec().same_review(&spec);
            if is_the_same {
                return Started { id: run.info.id.clone(), fresh: false };
            }
        }
        let id = self.unused(id);
        let info = RunInfo {
            id: id.clone(),
            cwd: spec.cwd,
            base: spec.base,
            branch: spec.branch,
            agents: spec.agents,
            state: RunState::Queued,
            stage: None,
            synthesis: false,
            error: None,
            started_at: now,
            ended_at: None,
            in_terminal: spec.in_terminal,
            task: None,
            terminals: Vec::new(),
        };
        let live = broadcast::channel(1024).0;
        self.runs.push(Run { info, context: spec.context, lines: VecDeque::new(), bytes: 0, live: Some(live), cancel: CancelToken::default() });
        self.prune();
        Started { id, fresh: true }
    }

    /// Ids are the time in milliseconds: two started in one get a suffix.
    fn unused(&self, id: String) -> String {
        let mut candidate = id.clone();
        let mut suffix = 1;
        while self.find(&candidate).is_some() {
            candidate = format!("{id}-{suffix}");
            suffix += 1;
        }
        candidate
    }

    fn prune(&mut self) {
        let mut finished = 0;
        for run in &self.runs {
            if !run.info.state.is_live() {
                finished += 1;
            }
        }
        let mut index = 0;
        while finished > KEPT_FINISHED && index < self.runs.len() {
            if self.runs[index].info.state.is_live() {
                index += 1;
                continue;
            }
            self.runs.remove(index);
            finished -= 1;
        }
    }

    pub(crate) fn info(&self, id: &str) -> Option<RunInfo> {
        self.find(id).map(|run| run.info.clone())
    }

    /// Where a review in terminals is done, once its task and terminals are open.
    pub(crate) fn placed(&mut self, id: &str, task: String, terminals: Vec<String>) {
        if let Some(run) = self.find_mut(id) {
            run.info.task = Some(task);
            run.info.terminals = terminals;
        }
    }

    /// How many of its agents have written their report. True when it moved.
    pub(crate) fn reported(&mut self, id: &str, written: usize, total: usize) -> bool {
        let Some(run) = self.find_mut(id) else { return false };
        let stage = Some(Stage { index: written, total, agent: run.info.agents.clone() });
        let moved = run.info.stage != stage;
        run.info.stage = stage;
        moved
    }

    pub(crate) fn spec(&self, id: &str) -> Option<Spec> {
        self.find(id).map(Run::spec)
    }

    pub(crate) fn token(&self, id: &str) -> Option<CancelToken> {
        self.find(id).map(|run| run.cancel.clone())
    }

    /// Its seat came: false when it was cancelled while it waited.
    pub(crate) fn begin(&mut self, id: &str) -> bool {
        let Some(run) = self.find_mut(id) else { return false };
        if run.info.state != RunState::Queued {
            return false;
        }
        run.info.state = RunState::Running;
        true
    }

    /// Keeps a line of the review and passes it to whoever follows it. True
    /// when the list changed with it (another stage, an error).
    pub(crate) fn record(&mut self, id: &str, line: String) -> bool {
        let Some(run) = self.find_mut(id) else { return false };
        let mut changed = false;
        match parse_stream_line(&line) {
            StreamLine::Batch { index, total, agent, .. } => {
                run.info.stage = Some(Stage { index, total, agent });
                changed = true;
            }
            StreamLine::Synthesis => {
                run.info.synthesis = true;
                changed = true;
            }
            StreamLine::Error(message) => {
                run.info.error = Some(message);
                changed = true;
            }
            StreamLine::Document(_) => run.forget_superseded(),
            _ => {}
        }
        if let Some(live) = &run.live {
            let _ = live.send(line.clone());
        }
        run.keep(line);
        changed
    }

    pub(crate) fn finish(&mut self, id: &str, state: RunState, now: u64) {
        let Some(run) = self.find_mut(id) else { return };
        if !run.info.state.is_live() {
            return;
        }
        run.info.state = state;
        run.info.ended_at = Some(now);
        run.live = None;
    }

    /// Stops it: at once if it was still waiting, else the agents are told
    /// and the run ends as they stop. False when there is no such review.
    pub(crate) fn cancel(&mut self, id: &str, now: u64) -> bool {
        let Some(run) = self.find_mut(id) else { return false };
        run.cancel.cancel();
        if run.info.state == RunState::Queued {
            self.finish(id, RunState::Cancelled, now);
        }
        true
    }

    /// Drops review `id`'s report from what it replays: the person deleted it.
    pub(crate) fn forget_document(&mut self, id: &str) -> bool {
        let Some(run) = self.find_mut(id) else { return false };
        run.retain_lines(|line| !bento_review::stream::is_document_line(line));
        true
    }

    /// Takes a finished one off the list. A live one has to be cancelled first.
    pub(crate) fn dismiss(&mut self, id: &str) -> bool {
        let Some(index) = self.runs.iter().position(|run| run.info.id == id) else { return false };
        if self.runs[index].info.state.is_live() {
            return false;
        }
        self.runs.remove(index);
        true
    }

    pub(crate) fn follow(&self, id: &str) -> Option<Follow> {
        let run = self.find(id)?;
        let live = run.live.as_ref().map(broadcast::Sender::subscribe);
        Some(Follow { replay: run.lines.iter().cloned().collect(), live })
    }

    /// The reviews of `cwd` (all of them without one), newest first.
    pub(crate) fn list(&self, cwd: Option<&str>) -> Vec<RunInfo> {
        let mut list = Vec::new();
        for run in self.runs.iter().rev() {
            let is_elsewhere = cwd.is_some_and(|cwd| cwd != run.info.cwd);
            if is_elsewhere {
                continue;
            }
            list.push(run.info.clone());
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(branch: &str, agents: &str) -> Spec {
        Spec { cwd: "/r".into(), base: "main".into(), branch: Some(branch.into()), context: None, agents: agents.into(), in_terminal: false }
    }

    fn state_of(registry: &Registry, id: &str) -> RunState {
        registry.list(None).into_iter().find(|info| info.id == id).unwrap().state
    }

    #[test]
    fn several_reviews_of_one_project_run_side_by_side() {
        let mut registry = Registry::default();
        let one = registry.start(spec("feat/a", "claude"), "1".into(), 1);
        let two = registry.start(spec("feat/b", "claude"), "2".into(), 2);
        let other_agents = registry.start(spec("feat/a", "codex"), "3".into(), 3);
        assert!(one.fresh && two.fresh && other_agents.fresh);
        assert_eq!(registry.list(Some("/r")).len(), 3);
    }

    #[test]
    fn the_same_review_asked_twice_while_it_runs_is_the_one_running() {
        let mut registry = Registry::default();
        let first = registry.start(spec("feat/a", "claude"), "1".into(), 1);
        let again = registry.start(spec("feat/a", "claude"), "2".into(), 2);
        assert_eq!(again, Started { id: first.id.clone(), fresh: false });

        registry.finish(&first.id, RunState::Done, 3);
        let after = registry.start(spec("feat/a", "claude"), "4".into(), 4);
        assert!(after.fresh, "once finished it can be reviewed again");
    }

    #[test]
    fn two_started_in_one_millisecond_get_two_ids() {
        let mut registry = Registry::default();
        let one = registry.start(spec("feat/a", "claude"), "7".into(), 1);
        let two = registry.start(spec("feat/b", "claude"), "7".into(), 1);
        assert_ne!(one.id, two.id);
    }

    #[tokio::test]
    async fn a_late_follower_hears_it_from_the_start_and_then_the_rest() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        registry.begin(&id);
        registry.record(&id, "[RUN:1]".into());
        registry.record(&id, "hola".into());

        let mut follow = registry.follow(&id).unwrap();
        assert_eq!(follow.replay, vec!["[RUN:1]".to_string(), "hola".to_string()]);
        registry.record(&id, "mundo".into());
        assert_eq!(follow.live.as_mut().unwrap().recv().await.unwrap(), "mundo");

        registry.finish(&id, RunState::Done, 2);
        assert!(follow.live.unwrap().recv().await.is_err(), "the end is heard");
        assert!(registry.follow(&id).unwrap().live.is_none(), "a finished one only replays");
    }

    #[test]
    fn the_list_says_which_stage_runs_and_what_went_wrong() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        assert!(registry.record(&id, "[BATCH:2/3:codex:seguridad]".into()));
        assert!(!registry.record(&id, "texto".into()), "text does not change the list");
        assert!(registry.record(&id, "[ERROR] sin cuota".into()));
        let info = &registry.list(None)[0];
        assert_eq!(info.stage, Some(Stage { index: 2, total: 3, agent: "codex".into() }));
        assert_eq!(info.error.as_deref(), Some("sin cuota"));
        assert!(registry.record(&id, "[SYNTHESIS]".into()));
        assert!(registry.list(None)[0].synthesis);
    }

    #[test]
    fn the_document_stands_for_the_text_before_it_but_not_for_the_markers() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        for line in ["[RUN:1]", "[BATCH:1/1:claude:todo]", "trozo", "[TOOL] Read", "[SESSION:claude:abc]", "[DOCUMENT]\n# Informe"] {
            registry.record(&id, line.into());
        }
        let replay = registry.follow(&id).unwrap().replay;
        assert_eq!(replay, vec!["[RUN:1]", "[BATCH:1/1:claude:todo]", "[SESSION:claude:abc]", "[DOCUMENT]\n# Informe"]);
    }

    #[test]
    fn one_cancelled_while_waiting_stops_at_once_and_never_starts() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        assert!(registry.cancel(&id, 2));
        assert_eq!(state_of(&registry, &id), RunState::Cancelled);
        assert!(!registry.begin(&id), "its seat came too late");
        assert!(registry.token(&id).unwrap().is_cancelled());
    }

    #[test]
    fn one_cancelled_while_running_ends_when_its_agents_stop() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        registry.begin(&id);
        registry.cancel(&id, 2);
        assert_eq!(state_of(&registry, &id), RunState::Running, "the agents are still stopping");
        assert!(registry.token(&id).unwrap().is_cancelled());
    }

    #[test]
    fn the_list_is_newest_first_and_of_the_project_asked() {
        let mut registry = Registry::default();
        registry.start(spec("feat/a", "claude"), "1".into(), 1);
        registry.start(Spec { cwd: "/otro".into(), ..spec("feat/b", "claude") }, "2".into(), 2);
        registry.start(spec("feat/c", "claude"), "3".into(), 3);
        let ids: Vec<String> = registry.list(Some("/r")).into_iter().map(|info| info.id).collect();
        assert_eq!(ids, ["3", "1"]);
        assert_eq!(registry.list(None).len(), 3);
    }

    #[test]
    fn what_ran_when_the_daemon_stopped_comes_back_interrupted() {
        let mut registry = Registry::default();
        let running = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        let done = registry.start(spec("feat/b", "claude"), "2".into(), 2).id;
        registry.begin(&running);
        registry.finish(&done, RunState::Done, 3);

        let back = Registry::restored(registry.saved());
        assert_eq!(state_of(&back, &running), RunState::Interrupted);
        assert_eq!(state_of(&back, &done), RunState::Done);
        assert_eq!(back.spec(&running), Some(spec("feat/a", "claude")), "enough to launch it again");
    }

    #[test]
    fn one_in_terminals_still_runs_after_the_daemon_comes_back() {
        let mut registry = Registry::default();
        let spec = Spec { in_terminal: true, ..spec("feat/a", "claude") };
        let id = registry.start(spec, "1".into(), 1).id;
        registry.begin(&id);
        registry.placed(&id, "/r-a".into(), vec!["pty-review-1-0".into()]);
        let back = Registry::restored(registry.saved());
        assert_eq!(state_of(&back, &id), RunState::Running, "its terminals outlived the daemon");
        assert_eq!(back.info(&id).unwrap().terminals, ["pty-review-1-0"]);
    }

    /// Killed between starting it and opening its terminals: nothing would
    /// ever watch it, and it would stay live, blocking the same review.
    #[test]
    fn one_in_terminals_that_never_got_them_comes_back_interrupted() {
        let mut registry = Registry::default();
        let id = registry.start(Spec { in_terminal: true, ..spec("feat/a", "claude") }, "1".into(), 1).id;
        registry.begin(&id);
        let back = Registry::restored(registry.saved());
        assert_eq!(state_of(&back, &id), RunState::Interrupted);
    }

    #[test]
    fn the_same_branch_in_a_terminal_and_in_the_background_are_two_reviews() {
        let mut registry = Registry::default();
        registry.start(spec("feat/a", "claude"), "1".into(), 1);
        let in_terminal = registry.start(Spec { in_terminal: true, ..spec("feat/a", "claude") }, "2".into(), 2);
        assert!(in_terminal.fresh);
    }

    #[test]
    fn the_list_says_how_many_agents_have_reported() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude,codex"), "1".into(), 1).id;
        assert!(registry.reported(&id, 1, 2));
        assert!(!registry.reported(&id, 1, 2), "no news");
        assert_eq!(registry.info(&id).unwrap().stage, Some(Stage { index: 1, total: 2, agent: "claude,codex".into() }));
    }

    #[test]
    fn old_finished_reviews_leave_the_list_and_live_ones_never_do() {
        let mut registry = Registry::default();
        let live = registry.start(spec("live", "claude"), "live".into(), 0).id;
        for index in 0..KEPT_FINISHED + 5 {
            let id = registry.start(spec(&format!("b{index}"), "claude"), format!("{index}"), index as u64).id;
            registry.finish(&id, RunState::Done, index as u64);
        }
        registry.start(spec("last", "claude"), "last".into(), 99);
        let list = registry.list(None);
        assert!(list.iter().any(|info| info.id == live));
        assert_eq!(list.len(), KEPT_FINISHED + 2, "the finished ones kept, the live one and the newest");
    }

    #[test]
    fn a_deleted_report_is_no_longer_replayed() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        registry.record(&id, "[RUN:1]".into());
        registry.record(&id, "[DOCUMENT]\n# Informe".into());
        registry.finish(&id, RunState::Done, 2);
        assert!(registry.forget_document(&id));
        assert_eq!(registry.follow(&id).unwrap().replay, ["[RUN:1]"]);
    }

    #[test]
    fn only_a_finished_review_can_be_taken_off_the_list() {
        let mut registry = Registry::default();
        let id = registry.start(spec("feat/a", "claude"), "1".into(), 1).id;
        assert!(!registry.dismiss(&id), "still running");
        registry.finish(&id, RunState::Failed, 2);
        assert!(registry.dismiss(&id));
        assert!(registry.list(None).is_empty());
    }
}
