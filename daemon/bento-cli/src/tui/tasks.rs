//! The Tasks tab's rail, as the app draws it: tasks grouped by project, each
//! row its branch, where it lives and its badges, a filter on top and the
//! clean / up-to-date bars at the bottom. Which badges a row gets, the bars'
//! counts and the filter are `bento_review::task_badges`, shared with the
//! other clients; this only words and colours them.

use bento_review::changes::WorktreeChange;
use bento_review::pr::PrStatus;
use bento_review::task_badges::{self, TaskBadge, TaskFacts};
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use serde_json::Value;

use super::changes::ChangesView;
use super::dock::Dock;
use super::new_task::NewTask;
use super::listing::{self, Entry};
use super::sidebar::{ItemStatus, RailGroup, SidebarItem};
use crate::i18n::{t, tf};

/// One task, with everything its row shows.
#[derive(Clone, Debug, Default)]
pub(super) struct TaskRow {
    /// The project it belongs to.
    pub(super) repo: String,
    pub(super) path: String,
    pub(super) branch: Option<String>,
    pub(super) changes: u32,
    pub(super) upstream_state: String,
    pub(super) upstream_behind: u32,
    /// Against the base branch on origin.
    pub(super) ahead: u32,
    pub(super) behind: u32,
    pub(super) pr: Option<PrStatus>,
    /// Some container of this task is running.
    pub(super) running: bool,
    /// The repo's own folder, as the daemon says (`is_main`): not a task.
    pub(super) is_main: bool,
}

/// A project's tasks, as `tasks.overview` answers them (`tasks.list` and its
/// rows without the counts read the same, those at zero).
pub(super) fn rows_from(data: &Value, repo: &str) -> Vec<TaskRow> {
    let tasks = data.as_array().map(Vec::as_slice).unwrap_or_default();
    tasks
        .iter()
        .map(|task| {
            let number = |section: &str, key: &str| task.get(section).and_then(|s| s.get(key)).and_then(Value::as_u64).unwrap_or(0) as u32;
            let text = |key: &str| task.get(key).and_then(Value::as_str).map(str::to_string);
            TaskRow {
                repo: repo.to_string(),
                path: text("path").unwrap_or_default(),
                branch: text("branch"),
                changes: number("status", "total"),
                upstream_state: task.get("upstream").and_then(|u| u.get("state")).and_then(Value::as_str).unwrap_or_default().to_string(),
                upstream_behind: number("upstream", "behind"),
                is_main: task.get("is_main").and_then(Value::as_bool).unwrap_or(false),
                ahead: task.get("ahead").and_then(Value::as_u64).unwrap_or(0) as u32,
                behind: task.get("behind").and_then(Value::as_u64).unwrap_or(0) as u32,
                running: task.get("running").and_then(Value::as_bool).unwrap_or(false),
                ..TaskRow::default()
            }
        })
        .collect()
}

impl TaskRow {
    /// The CLI does not read rebases nor backups yet: those badges stay off.
    fn facts(&self) -> TaskFacts {
        TaskFacts {
            changes: self.changes,
            ahead: self.ahead,
            behind: self.behind,
            upstream_state: self.upstream_state.clone(),
            upstream_behind: self.upstream_behind,
            pr: self.pr.clone(),
            ..TaskFacts::default()
        }
    }

    /// The rail row: branch, the last two folders of its path, its badges.
    pub(super) fn item(&self) -> SidebarItem {
        let label = self.branch.clone().unwrap_or_else(|| t("(sin rama)").to_string());
        let place = self.path.trim_end_matches('/').rsplit('/').take(2).collect::<Vec<_>>();
        let detail = place.into_iter().rev().collect::<Vec<_>>().join("/");
        let status = if self.running { ItemStatus::Active } else { ItemStatus::Idle };
        SidebarItem { badges: badge_spans(&task_badges::task_badges(&self.facts())), ..SidebarItem::new(label, detail, status) }
    }
}

/// The badges in words, each a chip coloured like the app's.
pub(super) fn badge_spans(badges: &[TaskBadge]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (index, badge) in badges.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(badge_span(badge));
    }
    spans
}

const ORANGE: Color = Color::Indexed(215);
const PLAIN: Style = Style::new().fg(Color::Indexed(250));
const GREY_CHIP: Style = Style::new().fg(Color::Indexed(245)).bg(Color::Indexed(237));
const RED_CHIP: Style = Style::new().fg(Color::Indexed(210)).bg(Color::Indexed(52));
const GREEN_CHIP: Style = Style::new().fg(Color::Indexed(114)).bg(Color::Indexed(22));
const PURPLE_CHIP: Style = Style::new().fg(Color::Indexed(183)).bg(Color::Indexed(54));
const ORANGE_CHIP: Style = Style::new().fg(ORANGE).bg(Color::Indexed(94));

fn chip(text: String, style: Style) -> Span<'static> {
    Span::styled(format!(" {text} "), style)
}

fn badge_span(badge: &TaskBadge) -> Span<'static> {
    match badge {
        // Not a chip in the app either: bare arrows, orange when behind.
        TaskBadge::AheadBehind { ahead, behind } => {
            let parts: Vec<String> = [(*ahead, '↑'), (*behind, '↓')].iter().filter(|(count, _)| *count > 0).map(|(count, arrow)| format!("{arrow}{count}")).collect();
            let style = if *behind > 0 { Style::new().fg(ORANGE) } else { PLAIN };
            Span::styled(parts.join(" "), style)
        }
        TaskBadge::Pr { state, failed, pending, attention } => {
            let text = match (*failed, *pending) {
                (0, 0) => pr_label(state).to_string(),
                (0, pending) => tf("PR · {pending} pendiente(s)", &[("pending", &pending)]),
                (failed, _) => tf("PR · {failed} fallo(s)", &[("failed", &failed)]),
            };
            let style = match state.as_str() {
                _ if *attention => RED_CHIP,
                "MERGED" => PURPLE_CHIP,
                "CLOSED" => RED_CHIP,
                "DRAFT" => GREY_CHIP,
                _ => GREEN_CHIP,
            };
            chip(text, style)
        }
        TaskBadge::Rebase { current, total: Some(total) } => chip(format!("rebase {}/{total}", current.unwrap_or(0)), ORANGE_CHIP),
        TaskBadge::Rebase { .. } => chip(t("rebase pausado").into(), ORANGE_CHIP),
        TaskBadge::Backup => chip(t("↶ respaldo").into(), GREY_CHIP),
        TaskBadge::RewrittenHistory => chip(t("historial reescrito").into(), RED_CHIP),
        TaskBadge::RemoteAhead { count } => chip(tf("remoto +{count}", &[("count", count)]), ORANGE_CHIP),
        TaskBadge::Unpublished => chip(t("sin publicar").into(), GREY_CHIP),
        TaskBadge::Changes { count } => chip(tf("{count} cambios", &[("count", count)]), RED_CHIP),
        TaskBadge::Clean => chip(t("limpio").into(), GREY_CHIP),
    }
}

fn pr_label(state: &str) -> &'static str {
    match state {
        "DRAFT" => t("PR borrador"),
        "MERGED" => t("PR fusionada"),
        "CLOSED" => t("PR cerrada"),
        _ => "PR",
    }
}

/// The rail's contents for a filter: the rows that match, grouped by project
/// in the order the projects come; the indices point into `rows`.
pub(super) struct Grouped {
    pub(super) visible: Vec<usize>,
    pub(super) groups: Vec<(String, std::ops::Range<usize>)>,
}

pub(super) fn group(rows: &[TaskRow], filter: &str) -> Grouped {
    let mut projects: Vec<&str> = Vec::new();
    for row in rows {
        if !projects.contains(&row.repo.as_str()) {
            projects.push(&row.repo);
        }
    }
    let mut grouped = Grouped { visible: Vec::new(), groups: Vec::new() };
    for project in projects {
        let start = grouped.visible.len();
        let matching = rows.iter().enumerate().filter(|(_, row)| {
            row.repo == project && task_badges::matches_filter(row.branch.as_deref(), &row.path, filter)
        });
        grouped.visible.extend(matching.map(|(index, _)| index));
        let end = grouped.visible.len();
        if end > start {
            grouped.groups.push((project.to_string(), start..end));
        }
    }
    grouped
}

pub(super) fn rail_groups<'a>(grouped: &'a Grouped, folded: &[String]) -> Vec<RailGroup<'a>> {
    grouped
        .groups
        .iter()
        .map(|(repo, items)| RailGroup { name: project_name(repo), items: items.clone(), folded: folded.contains(repo) })
        .collect()
}

/// Every project's tasks with their facts. The projects are the ones shared
/// with the app, read each time so one added there shows up here. The daemon
/// puts each row together (`tasks.overview`): counts and docker state too.
async fn read_rows(cwd: &str) -> std::io::Result<Vec<TaskRow>> {
    let mut rows = Vec::new();
    for repo in listing::task_repos(bento_core::task_repos::list(), cwd) {
        let data = crate::request_data(serde_json::json!({ "id": "1", "cmd": "tasks.overview", "cwd": repo })).await?;
        rows.extend(rows_from(&data, &repo));
    }
    Ok(rows)
}

/// A task's changes: the patch and `git status`, the same two the app reads,
/// cut per file by the shared rule.
async fn read_changes(path: &str) -> std::io::Result<Vec<WorktreeChange>> {
    let patch = crate::request_data(serde_json::json!({ "id": "1", "cmd": "tasks.diff", "cwd": path })).await?;
    let status = crate::request_data(serde_json::json!({ "id": "1", "cmd": "tasks.status", "cwd": path })).await?;
    let porcelain = status.get("raw").and_then(Value::as_str).unwrap_or_default();
    Ok(bento_review::changes::changed_files(patch.as_str().unwrap_or_default(), porcelain))
}

/// A project's name: the last folder of its path.
pub(super) fn project_name(repo: &str) -> &str {
    repo.trim_end_matches('/').rsplit('/').next().unwrap_or(repo)
}

/// How often the list is read again: each read runs several `git`s per task.
const LIST_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
/// How often the pull requests are asked again: each one is a `gh` call.
const PRS_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// A task's pull request as it arrives: its path and what `tasks.pr` said.
pub(super) type PrUpdate = (String, Option<PrStatus>);

/// A task's changed files as they arrive: its path and the files.
type ChangesUpdate = (String, Result<Vec<WorktreeChange>, String>);

type Channel<T> = (tokio::sync::mpsc::UnboundedSender<T>, tokio::sync::mpsc::UnboundedReceiver<T>);

/// What came in from the background. Everything slow (git, gh, docker) is
/// read off the panel's loop, so a key never waits for it.
pub(super) enum Arrival {
    /// The docked terminal's output.
    Dock,
    /// A pull request's answer.
    Pr,
    /// The list, read again; the error when it could not be.
    Rows(Option<String>),
    /// The selected task's changed files; the error when they could not be.
    Changes(Option<String>),
    /// A task asked for at the rail's foot, made or not.
    Created(super::new_task::Created),
    /// A task deleted, or why not.
    Deleted(super::delete_task::Deleted),
    /// A search across the task's files came back.
    Searched(super::code_search::Searched),
    /// The typing in the search box paused: time to search.
    SearchDue,
}

/// The Tasks tab's own state on top of the shared panel: every task with its
/// facts, the filter and the folded projects. The pull requests come in the
/// background, one by one, so a slow `gh` never holds the panel.
pub(super) struct TasksState {
    pub(super) rows: Vec<TaskRow>,
    pub(super) filter: String,
    pub(super) typing: bool,
    folded: Vec<String>,
    prs: std::collections::HashMap<String, Option<PrStatus>>,
    updates: Channel<PrUpdate>,
    lists: Channel<Result<Vec<TaskRow>, String>>,
    /// A read of the list is under way: another one would only queue up.
    listing: bool,
    changes_in: Channel<ChangesUpdate>,
    /// The task whose changes were asked for last; older answers are dropped.
    changes_wanted: String,
    listed_at: Option<std::time::Instant>,
    prs_asked_at: Option<std::time::Instant>,
    /// The selected task's changed files, in the middle column.
    pub(super) changes: ChangesView,
    /// The keyboard is on the changed files rather than on the rail.
    pub(super) focus_changes: bool,
    /// Whose changes `changes` holds, so another task starts closed.
    changes_of: String,
    /// The selected task's terminal, docked on the right.
    pub(super) dock: Dock,
    /// "Nueva tarea…" being typed.
    pub(super) naming: Option<NewTask>,
    /// "Añadir proyecto…" being typed.
    pub(super) adding: Option<super::add_project::AddProject>,
    /// "¿Eliminar la tarea?" waiting for its answer.
    pub(super) deleting: Option<super::delete_task::Deleting>,
    pub(super) deleted: Channel<super::delete_task::Deleted>,
    /// Looking for a word across the task's files, in the pane.
    pub(super) search: Option<super::code_search::CodeSearch>,
    pub(super) searched: Channel<super::code_search::Searched>,
    pub(super) created: Channel<super::new_task::Created>,
    /// A task just made, to select once the list has it.
    pub(super) wanted: Option<String>,
}

impl TasksState {
    pub(super) fn new() -> Self {
        Self {
            rows: Vec::new(),
            filter: String::new(),
            typing: false,
            folded: Vec::new(),
            prs: Default::default(),
            updates: tokio::sync::mpsc::unbounded_channel(),
            lists: tokio::sync::mpsc::unbounded_channel(),
            listing: false,
            changes_in: tokio::sync::mpsc::unbounded_channel(),
            changes_wanted: String::new(),
            listed_at: None,
            prs_asked_at: None,
            changes: ChangesView::new(),
            focus_changes: false,
            changes_of: String::new(),
            dock: Dock::new(),
            naming: None,
            adding: None,
            deleting: None,
            deleted: tokio::sync::mpsc::unbounded_channel(),
            search: None,
            searched: tokio::sync::mpsc::unbounded_channel(),
            created: tokio::sync::mpsc::unbounded_channel(),
            wanted: None,
        }
    }

    /// Asks for a task's changes in the background; `background` applies them.
    pub(super) fn start_changes(&mut self, path: &str) {
        self.changes_wanted = path.to_string();
        let (sender, path) = (self.changes_in.0.clone(), path.to_string());
        tokio::spawn(async move {
            let files = read_changes(&path).await.map_err(|error| error.to_string());
            let _ = sender.send((path, files));
        });
    }

    /// A task's changes coming in. Another task starts with its files closed;
    /// the same one keeps what was open.
    fn apply_changes(&mut self, (path, files): ChangesUpdate) -> Option<String> {
        if path != self.changes_wanted {
            return None;
        }
        let files = match files {
            Ok(files) => files,
            Err(error) => return Some(error),
        };
        if self.changes_of != path {
            let split = self.changes.split;
            self.changes = ChangesView::new();
            self.changes.split = split;
            self.changes_of = path;
        }
        self.changes.replace(files);
        None
    }

    /// A key while the changed files have the keyboard; false when it is not
    /// one of theirs.
    pub(super) fn changes_key(&mut self, key: crossterm::event::KeyEvent, width: u16) -> bool {
        use crossterm::event::KeyCode;
        if let Some(by) = super::changes::key_pan(key) {
            self.changes.pan(by, width);
            return true;
        }
        match key.code {
            KeyCode::Up => self.changes.move_cursor(-1),
            KeyCode::Down => self.changes.move_cursor(1),
            KeyCode::Enter | KeyCode::Char(' ') => self.changes.toggle(self.changes.cursor),
            KeyCode::Char('v') => self.changes.split = !self.changes.split,
            KeyCode::Left | KeyCode::Esc => self.focus_changes = false,
            _ => return false,
        }
        true
    }

    /// Whether the list is old enough to read again. `force` is a user asking.
    pub(super) fn due(&self, force: bool) -> bool {
        force || self.listed_at.is_none_or(|at| at.elapsed() >= LIST_EVERY)
    }

    /// Nothing to show yet because the first read is still on its way.
    pub(super) fn loading(&self) -> bool {
        self.listing && self.rows.is_empty()
    }

    /// Reads the list again in the background, unless a read is under way.
    pub(super) fn start_fetch(&mut self, cwd: &str) {
        if self.listing {
            return;
        }
        self.listing = true;
        let (sender, cwd) = (self.lists.0.clone(), cwd.to_string());
        tokio::spawn(async move {
            let _ = sender.send(read_rows(&cwd).await.map_err(|error| error.to_string()));
        });
    }

    /// The list coming in: the pull requests already known go back on their
    /// rows, and those are asked again when it is time.
    fn apply_rows(&mut self, rows: Result<Vec<TaskRow>, String>) -> Option<String> {
        self.listing = false;
        let mut rows = match rows {
            Ok(rows) => rows,
            Err(error) => return Some(error),
        };
        for row in &mut rows {
            row.pr = self.prs.get(&row.path).cloned().flatten();
        }
        self.rows = rows;
        self.listed_at = Some(std::time::Instant::now());
        self.ask_prs_if_due();
        None
    }

    fn ask_prs_if_due(&mut self) {
        let is_due = self.prs_asked_at.is_none_or(|at| at.elapsed() >= PRS_EVERY);
        if !is_due {
            return;
        }
        self.prs_asked_at = Some(std::time::Instant::now());
        let paths: Vec<String> = self.rows.iter().map(|row| row.path.clone()).collect();
        let sender = self.updates.0.clone();
        // One after another: a burst of `gh` calls is what rate limits are for.
        tokio::spawn(async move {
            for path in paths {
                let answer = crate::request_data(serde_json::json!({ "id": "1", "cmd": "tasks.pr", "cwd": path })).await;
                let pr = answer.ok().and_then(|data| serde_json::from_value::<PrStatus>(data).ok());
                if sender.send((path, pr)).is_err() {
                    return;
                }
            }
        });
    }

    /// Waits for whatever comes on its own and applies it: the docked
    /// terminal's output, a pull request, the list, or the changed files.
    pub(super) async fn background(&mut self) -> Arrival {
        tokio::select! {
            _ = self.dock.changed() => Arrival::Dock,
            Some(update) = self.updates.1.recv() => {
                self.apply_pr(update);
                Arrival::Pr
            }
            Some(rows) = self.lists.1.recv() => Arrival::Rows(self.apply_rows(rows)),
            Some(update) = self.changes_in.1.recv() => Arrival::Changes(self.apply_changes(update)),
            Some(created) = self.created.1.recv() => Arrival::Created(created),
            Some(deleted) = self.deleted.1.recv() => Arrival::Deleted(deleted),
            Some(searched) = self.searched.1.recv() => Arrival::Searched(searched),
            _ = super::code_search::pause_over(self.search.as_ref().and_then(|search| search.due)) => Arrival::SearchDue,
        }
    }

    pub(super) fn apply_pr(&mut self, (path, pr): PrUpdate) {
        for row in self.rows.iter_mut().filter(|row| row.path == path) {
            row.pr = pr.clone();
        }
        self.prs.insert(path, pr);
    }

    pub(super) fn grouped(&self) -> Grouped {
        group(&self.rows, &self.filter)
    }

    /// The rows on the rail, in the order they are drawn.
    pub(super) fn entries(&self, grouped: &Grouped) -> Vec<Entry> {
        grouped
            .visible
            .iter()
            .map(|index| &self.rows[*index])
            .map(|row| Entry { key: row.path.clone(), item: row.item(), body: None })
            .collect()
    }

    pub(super) fn toggle(&mut self, grouped: &Grouped, group: usize) {
        let Some((repo, _)) = grouped.groups.get(group) else { return };
        match self.folded.iter().position(|folded| folded == repo) {
            Some(index) => { self.folded.remove(index); }
            None => self.folded.push(repo.clone()),
        }
    }

    pub(super) fn folded(&self) -> &[String] {
        &self.folded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_review::pr::ChecksReport;
    use serde_json::json;

    fn row(repo: &str, path: &str, branch: &str) -> TaskRow {
        TaskRow { repo: repo.into(), path: path.into(), branch: Some(branch.into()), upstream_state: "synced".into(), ..TaskRow::default() }
    }

    fn pr(state: &str) -> PrStatus {
        serde_json::from_value(json!({ "state": state, "title": "t", "url": "u", "number": 1 })).unwrap()
    }

    fn text(spans: &[Span]) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn a_task_list_becomes_rows_of_its_project() {
        let data = json!([{ "path": "/r/wt", "branch": "feat/a", "status": { "total": 2 }, "upstream": { "state": "behind", "behind": 3 } }]);
        let rows = rows_from(&data, "/r/deitu");
        let read: Vec<_> = rows.iter().map(|r| (r.repo.as_str(), r.path.as_str(), r.branch.as_deref(), r.changes, r.upstream_state.as_str(), r.upstream_behind)).collect();
        assert_eq!(read, [("/r/deitu", "/r/wt", Some("feat/a"), 2, "behind", 3)]);
        assert!(rows_from(&Value::Null, "/r").is_empty());
    }

    #[test]
    fn the_overview_brings_each_row_its_counts_and_docker_state() {
        let data = json!([{ "path": "/r/wt", "ahead": 2, "behind": 5, "running": true }]);
        let row = &rows_from(&data, "/r")[0];
        assert_eq!((row.ahead, row.behind, row.running), (2, 5, true));
    }

    #[test]
    fn the_row_is_branch_place_and_badges() {
        let task = TaskRow { ahead: 19, behind: 32, upstream_state: "unpublished".into(), changes: 1, running: true, ..row("/r/deitu", "/u/irontec/deitu", "DEITU-1636") };
        let item = task.item();
        assert_eq!(item.label, "DEITU-1636");
        assert_eq!(item.detail, "irontec/deitu");
        assert!(item.status == ItemStatus::Active, "containers running");
        assert_eq!(text(&item.badges), "↑19 ↓32  sin publicar   1 cambios ");
    }

    #[test]
    fn badges_read_as_in_the_app() {
        let words = |badge: TaskBadge| text(&badge_spans(&[badge])).trim().to_string();
        assert_eq!(words(TaskBadge::AheadBehind { ahead: 5, behind: 0 }), "↑5");
        assert_eq!(words(TaskBadge::AheadBehind { ahead: 0, behind: 4 }), "↓4");
        let pr = |state: &str, failed, pending| TaskBadge::Pr { state: state.into(), failed, pending, attention: failed > 0 };
        assert_eq!(words(pr("OPEN", 0, 0)), "PR");
        assert_eq!(words(pr("DRAFT", 0, 0)), "PR borrador");
        assert_eq!(words(pr("MERGED", 0, 0)), "PR fusionada");
        assert_eq!(words(pr("CLOSED", 0, 0)), "PR cerrada");
        assert_eq!(words(pr("OPEN", 2, 1)), "PR · 2 fallo(s)");
        assert_eq!(words(pr("OPEN", 0, 1)), "PR · 1 pendiente(s)");
        assert_eq!(words(TaskBadge::RewrittenHistory), "historial reescrito");
        assert_eq!(words(TaskBadge::RemoteAhead { count: 2 }), "remoto +2");
        assert_eq!(words(TaskBadge::Unpublished), "sin publicar");
        assert_eq!(words(TaskBadge::Changes { count: 64 }), "64 cambios");
        assert_eq!(words(TaskBadge::Clean), "limpio");
        assert_eq!(words(TaskBadge::Rebase { current: Some(2), total: Some(5) }), "rebase 2/5");
        assert_eq!(words(TaskBadge::Rebase { current: None, total: None }), "rebase pausado");
        assert_eq!(words(TaskBadge::Backup), "↶ respaldo");
    }

    #[test]
    fn being_behind_is_orange_and_a_merged_pr_is_purple() {
        let behind = badge_spans(&[TaskBadge::AheadBehind { ahead: 1, behind: 4 }]);
        let ahead = badge_spans(&[TaskBadge::AheadBehind { ahead: 1, behind: 0 }]);
        assert_ne!(behind[0].style, ahead[0].style);
        let merged = badge_spans(&[TaskBadge::Pr { state: "MERGED".into(), failed: 0, pending: 0, attention: false }]);
        let open = badge_spans(&[TaskBadge::Pr { state: "OPEN".into(), failed: 0, pending: 0, attention: false }]);
        assert_ne!(merged[0].style, open[0].style);
    }

    #[test]
    fn a_task_just_made_is_picked_once_the_list_has_it() {
        let mut tasks = TasksState::new();
        tasks.wanted = Some("/x/bento-login".into());
        tasks.rows = vec![row("/x/bento", "/x/bento", "main")];
        assert_eq!(tasks.take_wanted(), None, "not listed yet");
        tasks.rows.push(row("/x/bento", "/x/bento-login", "feat/login"));
        assert_eq!(tasks.take_wanted().as_deref(), Some("/x/bento-login"));
        assert_eq!(tasks.take_wanted(), None, "picked once");
    }

    #[test]
    fn rows_are_grouped_by_project_and_filtered() {
        let rows = [
            row("/r/deitu", "/r/deitu", "DEITU-1636"),
            row("/r/ivoz", "/r/ivoz", "PROVIDER-2317"),
            row("/r/deitu", "/r/deitu-996", "DEITU-996"),
        ];
        let all = group(&rows, "");
        assert_eq!(all.visible, [0, 2, 1]);
        assert_eq!(all.groups, [("/r/deitu".to_string(), 0..2), ("/r/ivoz".to_string(), 2..3)]);
        let some = group(&rows, "provider");
        assert_eq!(some.visible, [1]);
        assert_eq!(some.groups, [("/r/ivoz".to_string(), 0..1)], "a project with no match is not shown");
    }

    #[test]
    fn a_pr_with_failing_checks_reads_as_failing() {
        let mut failing = pr("OPEN");
        failing.checks = ChecksReport { failed: 1, total: 1, ..ChecksReport::default() };
        let task = TaskRow { pr: Some(failing), ..row("/r", "/r/a", "a") };
        assert!(text(&task.item().badges).contains("PR · 1 fallo(s)"));
    }
}
