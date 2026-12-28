//! The daemon's reviews in the rail, like the task list: those running,
//! waiting their turn or recently finished, for the project open. The daemon
//! decides what each one is doing; this paints it and says what a key on a
//! row asks for. A review is the daemon's, so leaving one only stops
//! following it.

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::{Fetched, Focus, ReviewState, SidebarTab};
use crate::i18n::t;
use crate::tui::sidebar::{ItemStatus, SidebarItem};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stage {
    index: usize,
    total: usize,
    agent: String,
}

/// One review as the daemon lists it (`review_runs::RunInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RunRow {
    pub(super) id: String,
    cwd: String,
    pub(super) base: String,
    pub(super) branch: Option<String>,
    agents: String,
    state: String,
    stage: Option<Stage>,
    synthesis: bool,
    /// Done by agents in terminals of its task, which stay for the conversation.
    in_terminal: bool,
    task: Option<String>,
    terminals: Vec<String>,
    /// What its agent's terminal is doing: "working", "waiting" or "idle".
    activity: Option<String>,
}

impl RunRow {
    pub(super) fn is_live(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running")
    }

    pub(super) fn is_done(&self) -> bool {
        self.state == "done"
    }

    fn can_relaunch(&self) -> bool {
        matches!(self.state.as_str(), "failed" | "cancelled" | "interrupted")
    }
}

/// What the row says the review is doing.
pub(super) fn state_text(run: &RunRow) -> String {
    match (run.state.as_str(), &run.stage) {
        ("queued", _) => t("en cola").into(),
        ("running", _) if run.synthesis => t("verificando").into(),
        ("running", Some(stage)) => format!("{}/{} · {}", stage.index, stage.total, stage.agent),
        ("running", None) => t("empezando").into(),
        ("done", _) => t("terminada").into(),
        ("failed", _) => t("fallida").into(),
        ("cancelled", _) => t("cancelada").into(),
        ("interrupted", _) => t("interrumpida").into(),
        (other, _) => other.to_string(),
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(String::from)
}

fn stage_of(value: &Value) -> Option<Stage> {
    let stage = value.get("stage")?;
    let count = |key: &str| stage.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    Some(Stage { index: count("index")?, total: count("total")?, agent: text(stage, "agent")? })
}

/// One row of the daemon's list; None when it lacks what a row needs.
fn row_of(value: &Value) -> Option<RunRow> {
    Some(RunRow {
        id: text(value, "id")?,
        cwd: text(value, "cwd")?,
        base: text(value, "base")?,
        branch: text(value, "branch"),
        agents: text(value, "agents").unwrap_or_default(),
        state: text(value, "state")?,
        stage: stage_of(value),
        synthesis: value.get("synthesis").and_then(Value::as_bool).unwrap_or(false),
        in_terminal: value.get("in_terminal").and_then(Value::as_bool).unwrap_or(false),
        task: text(value, "task"),
        terminals: super::format::strings(value.get("terminals").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()),
        activity: text(value, "activity"),
    })
}

/// The daemon's list read into rows; one it cannot read is left out.
pub(super) fn rows_of(list: &[Value]) -> Vec<RunRow> {
    let mut rows = Vec::new();
    for value in list {
        if let Some(row) = row_of(value) {
            rows.push(row);
        }
    }
    rows
}

/// What a key on a review's row asks the daemon for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum RunAction {
    /// Show it in the drawer, from its first line.
    Follow(String),
    Cancel(String),
    /// Take a finished one off the list.
    Dismiss(String),
    Relaunch(String),
    /// Go to its agent's terminal, in its task: task and terminal.
    Terminal(String, String),
}

/// Its first agent's terminal, for one done in terminals.
fn terminal_of(run: &RunRow) -> Option<RunAction> {
    let task = run.task.clone()?;
    let terminal = run.terminals.first()?.clone();
    Some(RunAction::Terminal(task, terminal))
}

/// `↵` shows it (the terminal of one being done there, the report once
/// written), `t` goes to its terminal, `d` stops a live one or removes a
/// finished one, `r` launches again one that did not finish.
pub(super) fn action_for(run: &RunRow, key: char) -> Option<RunAction> {
    let id = run.id.clone();
    let is_in_its_terminal = run.in_terminal && run.is_live();
    match key {
        '\n' if is_in_its_terminal => terminal_of(run),
        '\n' => Some(RunAction::Follow(id)),
        't' => terminal_of(run),
        'd' if run.is_live() => Some(RunAction::Cancel(id)),
        'd' => Some(RunAction::Dismiss(id)),
        'r' if run.can_relaunch() => Some(RunAction::Relaunch(id)),
        _ => None,
    }
}

/// What its agent is doing in its terminal, said as the person reads it.
fn activity_text(run: &RunRow) -> Option<&'static str> {
    match run.activity.as_deref() {
        Some("working") => Some(t("trabajando")),
        Some("waiting") => Some(t("esperándote")),
        _ => None,
    }
}

/// A review's row: what it reviews, and what it is doing with whom.
pub(super) fn run_item(run: &RunRow) -> SidebarItem {
    let label = format!("  {}", run.branch.clone().unwrap_or_else(|| t("cambios sin commitear").into()));
    let mut detail = format!("  {} · {}", state_text(run), run.agents.replace(',', "+"));
    if let Some(activity) = activity_text(run) {
        detail.push_str(&format!(" · {activity}"));
    }
    let status = match run.is_live() {
        true => ItemStatus::Active,
        false => ItemStatus::Idle,
    };
    SidebarItem::new(label, detail, status)
}

/// Lists the daemon's reviews once, then again each time they change, onto
/// `tx` as the rest of the off-loop results go.
fn watch(tx: tokio::sync::mpsc::UnboundedSender<Fetched>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(mut stream) = bento_core::wire::connect(crate::addr()).await else { return };
        for cmd in ["review.groups", "review.runs_subscribe"] {
            let body = json!({ "id": cmd, "cmd": cmd }).to_string();
            if stream.write_all(&bento_core::wire::framed(&body)).await.is_err() {
                return;
            }
        }
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            let is_list = value.get("id").and_then(Value::as_str) == Some("review.groups");
            let is_news = value.get("event").and_then(Value::as_str) == Some("review.runs");
            let list = match (is_list, is_news) {
                (true, _) => value.get("data"),
                (_, true) => value.get("groups"),
                _ => None,
            };
            let Some(Value::Array(list)) = list else { continue };
            if tx.send(Fetched::Runs(list.clone())).is_err() {
                return;
            }
        }
    })
}

/// Where the daemon opened a review in terminals: its task and its first
/// terminal, or why it could not.
pub(super) fn launched_of(answer: &Value) -> Result<(String, String), String> {
    if let Some(error) = answer.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    let task = answer.get("task").and_then(Value::as_str).ok_or_else(|| t("la review no abrió ninguna terminal").to_string())?;
    let terminal = answer.pointer("/terminals/0").and_then(Value::as_str).ok_or_else(|| t("la review no abrió ninguna terminal").to_string())?;
    Ok((task.to_string(), terminal.to_string()))
}

/// Asks the daemon to act on a review and leaves the answer to the list,
/// which hears every change.
fn send(cmd: &'static str, id: String) {
    tokio::spawn(async move {
        let _ = crate::request_data(json!({ "id": "1", "cmd": cmd, "run_id": id })).await;
    });
}

impl ReviewState {
    /// Opens the rail on the reviews, listening to them from then on.
    pub(super) fn open_runs(&mut self) {
        if self.runs_task.is_none() {
            self.runs_task = Some(watch(self.work_tx.clone()));
        }
        self.sidebar_tab = SidebarTab::Reviews;
        self.focus = Focus::Sidebar;
    }

    /// Whether the keyboard is on the reviews' rail.
    pub(super) fn on_runs_rail(&self) -> bool {
        matches!(self.sidebar_tab, SidebarTab::Reviews) && matches!(self.focus, Focus::Sidebar)
    }

    /// Whether `r` on the rail means "again" rather than "a new review".
    pub(super) fn relaunches_selected(&self) -> bool {
        self.on_runs_rail() && self.selected_run().is_some_and(|run| run.can_relaunch())
    }

    /// A key on the reviews' rail: true when it was one of theirs.
    pub(super) fn runs_key(&mut self, key: char) -> bool {
        if key == '\n' && self.fold_selected_project() {
            return true;
        }
        let Some(run) = self.selected_run() else { return false };
        match action_for(&run, key) {
            Some(RunAction::Follow(id)) => {
                self.leave_terminal();
                self.follow_run(&id, (run.base.clone(), run.branch.clone()));
                // One done in a terminal keeps its conversation under its report.
                if let Some(RunAction::Terminal(task, terminal)) = terminal_of(&run) {
                    self.terminal_wanted = Some((task, terminal));
                }
            }
            Some(RunAction::Cancel(id)) => send("review.cancel", id),
            Some(RunAction::Dismiss(id)) => send("review.dismiss", id),
            Some(RunAction::Relaunch(id)) => self.launch(json!({ "id": "1", "cmd": "review.relaunch", "run_id": id })),
            Some(RunAction::Terminal(task, terminal)) => self.terminal_wanted = Some((task, terminal)),
            None => return false,
        }
        true
    }

    /// Launches a review (or launches one again) in terminals of its task;
    /// the answer takes the CLI to its terminal.
    pub(super) fn launch(&mut self, body: Value) {
        self.status = t("abriendo la review en una terminal…").into();
        let tx = self.work_tx.clone();
        tokio::spawn(async move {
            let launched = match crate::request_data(body).await {
                Ok(answer) => launched_of(&answer),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(Fetched::Launched(launched));
        });
    }

    /// Where the daemon opened it, or why it could not.
    pub(super) fn launched(&mut self, launched: Result<(String, String), String>) {
        match launched {
            Ok(place) => {
                self.status.clear();
                self.terminal_wanted = Some(place);
            }
            Err(reason) => self.status = reason,
        }
    }

    /// The terminal to go to, once: the task's and the terminal's.
    pub(in crate::tui) fn take_terminal_wanted(&mut self) -> Option<(String, String)> {
        self.terminal_wanted.take()
    }

    /// Shows review `id` in the drawer from its first line; `filed` is what
    /// it compared, which is what asking about it needs.
    pub(super) fn follow_run(&mut self, id: &str, filed: (String, Option<String>)) {
        self.output.clear();
        self.has_document = false;
        self.session_id = None;
        self.session_agent = None;
        self.filed = Some(filed);
        self.begin_stream(json!({ "id": "1", "cmd": "review.follow", "run_id": id }), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, cwd: &str, state: &str) -> Value {
        json!({ "id": id, "cwd": cwd, "base": "main", "branch": "feat/a", "agents": "claude,codex", "state": state, "stage": null, "synthesis": false, "error": null, "started_at": 1, "ended_at": null })
    }

    /// The daemon's groups: one project with these reviews.
    fn one_project(runs: Vec<Value>) -> Vec<Value> {
        vec![json!({ "project": "/r", "name": "r", "rows": runs })]
    }

    fn row(state: &str) -> RunRow {
        rows_of(&[run("1", "/r", state)]).remove(0)
    }

    #[test]
    fn each_row_says_what_its_review_is_doing() {
        assert_eq!(state_text(&row("queued")), "en cola");
        assert_eq!(state_text(&row("interrupted")), "interrumpida");
        let mut running = row("running");
        running.stage = Some(Stage { index: 2, total: 3, agent: "codex".into() });
        assert_eq!(state_text(&running), "2/3 · codex");
        running.synthesis = true;
        assert_eq!(state_text(&running), "verificando");
    }

    #[test]
    fn a_key_on_a_row_asks_for_what_suits_its_state() {
        assert_eq!(action_for(&row("running"), 'd'), Some(RunAction::Cancel("1".into())));
        assert_eq!(action_for(&row("queued"), 'd'), Some(RunAction::Cancel("1".into())));
        assert_eq!(action_for(&row("done"), 'd'), Some(RunAction::Dismiss("1".into())));
        assert_eq!(action_for(&row("failed"), 'r'), Some(RunAction::Relaunch("1".into())));
        assert_eq!(action_for(&row("done"), 'r'), None, "a finished one is a new review");
        assert_eq!(action_for(&row("running"), '\n'), Some(RunAction::Follow("1".into())));
    }

    #[test]
    fn a_row_shows_its_branch_its_agents_and_what_its_agent_is_doing() {
        let mut waiting = run("1", "/r", "running");
        waiting["activity"] = json!("waiting");
        let rows = rows_of(&[run("1", "/r", "queued"), waiting]);
        let item = run_item(&rows[0]);
        assert_eq!(item.label.trim(), "feat/a");
        assert_eq!(item.detail.trim(), "en cola · claude+codex");
        assert!(matches!(item.status, ItemStatus::Active));
        assert!(run_item(&rows[1]).detail.ends_with("esperándote"));
    }

    #[test]
    fn a_review_opened_in_a_terminal_says_which_one_to_go_to() {
        let answer = json!({ "run_id": "1", "fresh": true, "task": "/r-a", "terminals": ["pty-review-1-0", "pty-review-1-1"], "error": null });
        assert_eq!(launched_of(&answer), Ok(("/r-a".to_string(), "pty-review-1-0".to_string())));
        let refused = json!({ "run_id": "1", "fresh": true, "task": null, "terminals": [], "error": "la rama feat/x no existe" });
        assert_eq!(launched_of(&refused), Err("la rama feat/x no existe".to_string()));
    }

    #[test]
    fn the_answer_to_a_launch_takes_the_cli_to_its_terminal() {
        let mut state = ReviewState::new("/r".to_string());
        state.apply_fetched(Fetched::Launched(Ok(("/r-a".into(), "pty-review-1-0".into()))));
        assert_eq!(state.take_terminal_wanted(), Some(("/r-a".to_string(), "pty-review-1-0".to_string())));
        assert_eq!(state.take_terminal_wanted(), None, "once");
        state.apply_fetched(Fetched::Launched(Err("no".into())));
        assert_eq!(state.take_terminal_wanted(), None);
        assert!(state.status.contains("no"));
    }

    #[test]
    fn a_review_in_terminals_is_gone_to_with_enter_while_it_runs() {
        let mut live = run("1", "/r", "running");
        live["in_terminal"] = json!(true);
        live["task"] = json!("/r-a");
        live["terminals"] = json!(["pty-review-1-0"]);
        let row = rows_of(&[live]).remove(0);
        assert_eq!(action_for(&row, '\n'), Some(RunAction::Terminal("/r-a".into(), "pty-review-1-0".into())));
        let mut done = row.clone();
        done.state = "done".into();
        assert_eq!(action_for(&done, '\n'), Some(RunAction::Follow("1".into())), "a finished one shows its report");
        assert_eq!(action_for(&done, 't'), Some(RunAction::Terminal("/r-a".into(), "pty-review-1-0".into())), "and t still goes to the conversation");
    }

    #[test]
    fn r_relaunches_only_on_the_reviews_rail_over_one_that_did_not_finish() {
        let mut state = ReviewState::new("/r".to_string());
        state.apply_runs(one_project(vec![run("1", "/r", "failed")]));
        state.runs_selected = 1;
        assert!(!state.relaunches_selected(), "the rail is on the branches");
        state.sidebar_tab = SidebarTab::Reviews;
        state.focus = Focus::Sidebar;
        assert!(state.relaunches_selected());
    }
}
