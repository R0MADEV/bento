//! The daemon's reviews in the rail, like the task list: those running,
//! waiting their turn or recently finished, for the project open. The daemon
//! decides what each one is doing, what it may offer and what it opens; this
//! paints it and says what a key on a row asks for. A review is the
//! daemon's, so leaving one only stops following it.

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

/// One review as the daemon lists it (`review_runs::groups::Row`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RunRow {
    pub(super) id: String,
    pub(super) base: String,
    pub(super) branch: Option<String>,
    state: String,
    stage: Option<Stage>,
    synthesis: bool,
    task: Option<String>,
    /// What its agent's terminal is doing: "working", "waiting" or "idle".
    activity: Option<String>,
    /// Queued or running, as the daemon says.
    live: bool,
    /// What the row may offer: "stop", "relaunch", "dismiss".
    actions: Vec<String>,
    /// What Enter on it shows: "terminal" or "report".
    opens: String,
    /// The terminal to show when it opens in one.
    focus_terminal: Option<String>,
    /// Its task's folder, as Tasks names it.
    folder: Option<String>,
    agent_list: Vec<String>,
}

impl RunRow {
    fn offers(&self, action: &str) -> bool {
        self.actions.iter().any(|offered| offered == action)
    }
}

/// A review's terminal to go to: the review, its task and the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::tui) struct ReviewTerminal {
    pub(in crate::tui) run: String,
    pub(in crate::tui) task: String,
    pub(in crate::tui) terminal: String,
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

fn texts(value: &Value, key: &str) -> Vec<String> {
    super::format::strings(value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default())
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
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
        base: text(value, "base")?,
        branch: text(value, "branch"),
        state: text(value, "state")?,
        stage: stage_of(value),
        synthesis: flag(value, "synthesis"),
        task: text(value, "task"),
        activity: text(value, "activity"),
        live: flag(value, "live"),
        actions: texts(value, "actions"),
        opens: text(value, "opens").unwrap_or_default(),
        focus_terminal: text(value, "focus_terminal"),
        folder: text(value, "folder"),
        agent_list: texts(value, "agent_list"),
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
    /// Go to its agent's terminal, in its task.
    Terminal(ReviewTerminal),
}

/// The terminal the daemon says to show for it, if it has one.
fn terminal_of(run: &RunRow) -> Option<ReviewTerminal> {
    let task = run.task.clone()?;
    let terminal = run.focus_terminal.clone()?;
    Some(ReviewTerminal { run: run.id.clone(), task, terminal })
}

/// `↵` shows what the daemon says the row opens (its terminal or its
/// report), `t` goes to its terminal, `d` stops or removes it and `r`
/// launches it again, each only when the daemon offers it.
pub(super) fn action_for(run: &RunRow, key: char) -> Option<RunAction> {
    let id = run.id.clone();
    let opens_terminal = run.opens == "terminal";
    match key {
        '\n' if opens_terminal => terminal_of(run).map(RunAction::Terminal),
        '\n' => Some(RunAction::Follow(id)),
        't' => terminal_of(run).map(RunAction::Terminal),
        'd' if run.offers("stop") => Some(RunAction::Cancel(id)),
        'd' if run.offers("dismiss") => Some(RunAction::Dismiss(id)),
        'r' if run.offers("relaunch") => Some(RunAction::Relaunch(id)),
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

/// A review's row: what it reviews, and what it is doing, with whom and where.
pub(super) fn run_item(run: &RunRow) -> SidebarItem {
    let label = format!("  {}", run.branch.clone().unwrap_or_else(|| t("cambios sin commitear").into()));
    let mut detail = format!("  {} · {}", state_text(run), run.agent_list.join("+"));
    if let Some(activity) = activity_text(run) {
        detail.push_str(&format!(" · {activity}"));
    }
    if let Some(folder) = &run.folder {
        detail.push_str(&format!(" · {folder}"));
    }
    let status = match run.live {
        true => ItemStatus::Active,
        false => ItemStatus::Idle,
    };
    SidebarItem::new(label, detail, status)
}

/// The groups and summary a line of the watch carries: the answer to
/// `review.overview`, or a `review.runs` event. None for anything else.
fn view_of(value: &Value) -> Option<&Value> {
    let is_overview = value.get("id").and_then(Value::as_str) == Some("review.overview");
    if is_overview {
        return value.get("data");
    }
    let is_news = value.get("event").and_then(Value::as_str) == Some("review.runs");
    if is_news {
        return Some(value);
    }
    None
}

/// Lists the daemon's reviews once, then again each time they change, onto
/// `tx` as the rest of the off-loop results go.
fn watch(tx: tokio::sync::mpsc::UnboundedSender<Fetched>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(mut stream) = bento_core::wire::connect(crate::addr()).await else { return };
        for cmd in ["review.overview", "review.runs_subscribe"] {
            let body = json!({ "id": cmd, "cmd": cmd }).to_string();
            if stream.write_all(&bento_core::wire::framed(&body)).await.is_err() {
                return;
            }
        }
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            let Some(view) = view_of(&value) else { continue };
            if tx.send(Fetched::Runs(view.clone())).is_err() {
                return;
            }
        }
    })
}

/// Where the daemon opened a review in terminals: the review, its task and
/// its first terminal, or why it could not.
pub(super) fn launched_of(answer: &Value) -> Result<ReviewTerminal, String> {
    if let Some(error) = answer.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    let none_opened = || t("la review no abrió ninguna terminal").to_string();
    let field = |pointer: &str| answer.pointer(pointer).and_then(Value::as_str).map(String::from);
    let run = field("/run_id").ok_or_else(none_opened)?;
    let task = field("/task").ok_or_else(none_opened)?;
    let terminal = field("/terminals/0").ok_or_else(none_opened)?;
    Ok(ReviewTerminal { run, task, terminal })
}

/// Asks the daemon `cmd` about review `id` and leaves the answer to the
/// list, which hears every change.
pub(super) fn send(cmd: &'static str, id: String) {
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
        self.on_runs_rail() && self.selected_run().is_some_and(|run| run.offers("relaunch"))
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
                if let Some(wanted) = terminal_of(&run) {
                    self.terminal_wanted = Some(wanted);
                }
            }
            Some(RunAction::Cancel(id)) => send("review.cancel", id),
            Some(RunAction::Dismiss(id)) => send("review.dismiss", id),
            Some(RunAction::Relaunch(id)) => self.launch(json!({ "id": "1", "cmd": "review.relaunch", "run_id": id })),
            Some(RunAction::Terminal(wanted)) => self.terminal_wanted = Some(wanted),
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
    pub(super) fn launched(&mut self, launched: Result<ReviewTerminal, String>) {
        match launched {
            Ok(place) => {
                self.status.clear();
                self.terminal_wanted = Some(place);
            }
            Err(reason) => self.status = reason,
        }
    }

    /// The review's terminal to go to, once.
    pub(in crate::tui) fn take_terminal_wanted(&mut self) -> Option<ReviewTerminal> {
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

    /// A row as the daemon sends it, with what it decided left blank.
    fn run(id: &str, state: &str) -> Value {
        json!({
            "id": id, "cwd": "/r", "base": "main", "branch": "feat/a", "agents": "claude,codex", "state": state, "stage": null,
            "synthesis": false, "error": null, "started_at": 1, "ended_at": null, "in_terminal": false, "task": null, "terminals": [],
            "activity": null, "live": false, "actions": [], "opens": "report", "focus_terminal": null, "folder": null, "agent_list": ["claude", "codex"],
        })
    }

    /// Review "1", running, with these fields as the daemon decided them.
    fn row_with(fields: Value) -> RunRow {
        let mut value = run("1", "running");
        for (key, field) in fields.as_object().cloned().unwrap_or_default() {
            value[key] = field;
        }
        rows_of(&[value]).remove(0)
    }

    fn row(state: &str) -> RunRow {
        rows_of(&[run("1", state)]).remove(0)
    }

    fn place(run: &str, task: &str, terminal: &str) -> ReviewTerminal {
        ReviewTerminal { run: run.into(), task: task.into(), terminal: terminal.into() }
    }

    /// The daemon's overview: one project with these reviews.
    fn one_project(runs: Vec<Value>) -> Value {
        json!({ "groups": [{ "project": "/r", "name": "r", "rows": runs }], "summary": { "done": 0, "total": 1, "live": 0 } })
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
    fn d_and_r_ask_only_for_what_the_daemon_offers() {
        let stoppable = row_with(json!({ "actions": ["stop"] }));
        assert_eq!(action_for(&stoppable, 'd'), Some(RunAction::Cancel("1".into())));
        assert_eq!(action_for(&stoppable, 'r'), None);
        let finished = row_with(json!({ "state": "done", "actions": ["dismiss"] }));
        assert_eq!(action_for(&finished, 'd'), Some(RunAction::Dismiss("1".into())));
        assert_eq!(action_for(&finished, 'r'), None, "a finished one is a new review");
        let failed = row_with(json!({ "actions": ["relaunch", "dismiss"] }));
        assert_eq!(action_for(&failed, 'r'), Some(RunAction::Relaunch("1".into())));
        assert_eq!(action_for(&failed, 'd'), Some(RunAction::Dismiss("1".into())));
        assert_eq!(action_for(&row_with(json!({ "actions": [] })), 'd'), None, "nothing offered, nothing asked");
    }

    #[test]
    fn enter_opens_what_the_daemon_says_the_row_opens() {
        let in_terminal = row_with(json!({ "opens": "terminal", "task": "/r-a", "focus_terminal": "pty-review-1-1" }));
        assert_eq!(action_for(&in_terminal, '\n'), Some(RunAction::Terminal(place("1", "/r-a", "pty-review-1-1"))));
        let report = row_with(json!({ "opens": "report", "task": "/r-a", "focus_terminal": "pty-review-1-1" }));
        assert_eq!(action_for(&report, '\n'), Some(RunAction::Follow("1".into())), "running, it still shows its report");
        assert_eq!(action_for(&report, 't'), Some(RunAction::Terminal(place("1", "/r-a", "pty-review-1-1"))), "t goes to the conversation");
        assert_eq!(action_for(&row_with(json!({ "opens": "report" })), 't'), None, "without a terminal to go to");
    }

    #[test]
    fn a_row_shows_its_branch_its_agents_its_folder_and_what_its_agent_is_doing() {
        let queued = row_with(json!({ "state": "queued", "live": true, "agents": "not,this", "folder": "r-a" }));
        let item = run_item(&queued);
        assert_eq!(item.label.trim(), "feat/a");
        assert_eq!(item.detail.trim(), "en cola · claude+codex · r-a");
        assert!(matches!(item.status, ItemStatus::Active));
        let waiting = row_with(json!({ "state": "running", "live": false, "activity": "waiting" }));
        assert!(run_item(&waiting).detail.ends_with("esperándote"));
        assert!(matches!(run_item(&waiting).status, ItemStatus::Idle), "live is the daemon's word");
    }

    #[test]
    fn the_overview_and_every_change_carry_the_groups_and_the_summary() {
        let overview = json!({ "groups": [], "summary": { "done": 1, "total": 2, "live": 1 } });
        let answer = json!({ "id": "review.overview", "ok": true, "data": overview });
        assert_eq!(view_of(&answer), Some(&overview));
        let news = json!({ "event": "review.runs", "runs": [], "groups": [], "summary": { "done": 0, "total": 0, "live": 0 } });
        assert_eq!(view_of(&news), Some(&news));
        assert_eq!(view_of(&json!({ "id": "review.runs_subscribe", "ok": true, "data": true })), None);
    }

    #[test]
    fn a_review_opened_in_a_terminal_says_which_one_to_go_to() {
        let answer = json!({ "run_id": "1", "fresh": true, "task": "/r-a", "terminals": ["pty-review-1-0", "pty-review-1-1"], "error": null });
        assert_eq!(launched_of(&answer), Ok(place("1", "/r-a", "pty-review-1-0")));
        let refused = json!({ "run_id": "1", "fresh": true, "task": null, "terminals": [], "error": "la rama feat/x no existe" });
        assert_eq!(launched_of(&refused), Err("la rama feat/x no existe".to_string()));
        let none = json!({ "run_id": "1", "fresh": true, "task": "/r-a", "terminals": [], "error": null });
        assert_eq!(launched_of(&none), Err("la review no abrió ninguna terminal".to_string()));
    }

    #[test]
    fn the_answer_to_a_launch_takes_the_cli_to_its_terminal() {
        let mut state = ReviewState::new("/r".to_string());
        state.apply_fetched(Fetched::Launched(Ok(place("1", "/r-a", "pty-review-1-0"))));
        assert_eq!(state.take_terminal_wanted(), Some(place("1", "/r-a", "pty-review-1-0")));
        assert_eq!(state.take_terminal_wanted(), None, "once");
        state.apply_fetched(Fetched::Launched(Err("no".into())));
        assert_eq!(state.take_terminal_wanted(), None);
        assert!(state.status.contains("no"));
    }

    #[test]
    fn r_relaunches_only_on_the_reviews_rail_over_one_the_daemon_offers_to_relaunch() {
        let mut failed = run("1", "failed");
        failed["actions"] = json!(["relaunch", "dismiss"]);
        let mut state = ReviewState::new("/r".to_string());
        state.apply_runs(one_project(vec![failed]));
        state.runs_selected = 1;
        assert!(!state.relaunches_selected(), "the rail is on the branches");
        state.sidebar_tab = SidebarTab::Reviews;
        state.focus = Focus::Sidebar;
        assert!(state.relaunches_selected());
        state.apply_runs(one_project(vec![run("1", "failed")]));
        assert!(!state.relaunches_selected(), "not offered");
    }
}
