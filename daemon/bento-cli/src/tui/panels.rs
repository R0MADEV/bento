//! The Tasks, Docker and Notes tabs. Each asks the daemon what there is
//! (`tasks.*`, `docker.*`, `notes.*`, the commands the app and the phone use)
//! and shows it through `browse`; what each row says is `listing`'s.

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use tokio_stream::StreamExt;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;

mod arrivals;
mod bars;
mod help;
mod detail;
mod docker_log;
mod docker_tab;
mod editor;
mod jira_form;
mod jira_board_tab;
mod jira_state;
mod jira_tab;
mod listed;
mod note_tab;
mod rules_tab;
mod notes_state;
mod searching;
mod deleting;
mod naming;
mod rail_head;
pub(in crate::tui) mod remembered;
mod select;
mod shelf;
mod task_tab;

use super::browse::{self, Browser, View};
use super::code_search::CodeSearch;
use super::listing::{self, Entry};
use super::nav::{self, Routed, Tab};
use super::rail::{self, toggle_sidebar, RailClick, RailMouse, Wheel};
use super::sidebar::SidebarItem;
use super::tasks::{self, TasksState};
use crate::i18n::t;

/// What one turn of the panel asks of the loop.
pub(super) enum Step {
    Stay,
    Quit,
    Switch(Tab),
}

/// The rail's width and drag, which every tab shares.
pub(super) struct Rail<'a> {
    pub(super) width: &'a mut u16,
    pub(super) restored: &'a mut u16,
    pub(super) dragging: &'a mut bool,
}

/// Draws the panel and waits for one thing to happen: an event, or the tick
/// that fetches its list again.
pub(super) async fn turn(
    panel: &mut Panel,
    terminal: &mut ratatui::DefaultTerminal,
    events: &mut EventStream,
    (refresh, wheel): (&mut tokio::time::Interval, &mut Wheel),
    rail: Rail<'_>,
) -> std::io::Result<Step> {
    terminal.draw(|f| {
        nav::draw(f, f.area(), panel.tab);
        panel.draw(f, nav::panel_area(f.area()), *rail.width);
    })?;
    panel.fit_dock();
    // The pointer moving with no button down changes nothing here, and the
    // terminal reports every cell it crosses: waiting past those, instead of
    // drawing the whole panel again for each, is what keeps the mouse light.
    let event = loop {
        let event = tokio::select! {
            _ = refresh.tick() => {
                panel.refresh(false).await;
                return Ok(Step::Stay);
            }
            _ = panel.background() => return Ok(Step::Stay),
            _ = super::ci_notice::changed() => return Ok(Step::Stay),
            event = events.next() => event,
        };
        let is_bare_move = matches!(&event, Some(Ok(event)) if rail::is_bare_move(event));
        if !is_bare_move {
            break event;
        }
    };
    let Some(Ok(event)) = event else { return Ok(Step::Stay) };
    let event = match nav::route(event, terminal.size()?.width) {
        Routed::Panel(event) => event,
        Routed::Switch(tab) => return Ok(Step::Switch(tab)),
        Routed::Ignored => return Ok(Step::Stay),
    };
    // The docked terminal in use takes every key — Tab, Ctrl+C, q — but F12,
    // which hands the keyboard back, as it does in the Terminals tab.
    if let (Event::Key(key), true) = (&event, panel.dock_focused()) {
        panel.dock_key(*key);
        return Ok(Step::Stay);
    }
    if let Event::Paste(text) = &event {
        panel.paste(text, rail.width, rail.restored).await;
        return Ok(Step::Stay);
    }
    match event {
        Event::Key(key) if rail::quits(key, panel.typing()) => return Ok(Step::Quit),
        Event::Key(key) => {
            // Typing a folder, Tab completes it instead.
            if let Some(by) = nav::cycle(key).filter(|_| !panel.typing_folder()) {
                return Ok(Step::Switch(panel.tab.step(by)));
            }
            panel.key(key, rail.width, rail.restored).await;
        }
        Event::Mouse(mouse) if super::changes::mouse_pan(mouse).is_some() => panel.pan(mouse, *rail.width),
        Event::Mouse(mouse) if rail::is_wheel(mouse) => {
            let (burst, _) = rail::drain_wheel(events, mouse).await;
            // The rail walks its rows one at a time, so a gesture is damped
            // there; code and the terminal move with the wheel, line for event.
            let step = if mouse.column < *rail.width { wheel.add(burst) } else { Some(burst * rail::LINES_PER_EVENT) };
            if let Some(step) = step {
                let total = nav::panel_size(terminal)?.width;
                panel.wheel(mouse.column, (*rail.width, total), step).await;
            }
        }
        Event::Mouse(mouse) => {
            let layout = panel.layout();
            let mut mouse_rail = RailMouse::over(terminal, (rail.width, rail.restored, rail.dragging), panel.rows())?;
            mouse_rail.layout = layout.as_deref();
            mouse_rail.header_lines = panel.header_lines();
            panel.mouse(mouse_rail, mouse).await;
        }
        _ => {}
    }
    // A note to edit takes the screen, which only this loop holds.
    panel.run_pending_edit(terminal, events).await?;
    Ok(Step::Stay)
}

pub(super) struct Panel {
    pub(super) tab: Tab,
    /// The repository whose tasks are listed: where the CLI was started.
    cwd: String,
    entries: Vec<Entry>,
    browser: Browser,
    detail: detail::Detail,
    status: String,
    /// The Tasks tab's own state; None on the other tabs.
    tasks: Option<TasksState>,
    /// The Notes tab's own state; None on the other tabs.
    notes: Option<notes_state::NotesState>,
    /// The Jira tab's own state; None on the other tabs.
    jira: Option<jira_state::JiraState>,
    /// The Rules tab's own state; None on the other tabs.
    rules: Option<rules_tab::RulesState>,
    /// The detail pane's inside (width, height) as last drawn: keys and
    /// clicks on the changed files need it to find their line.
    pane: std::cell::Cell<(u16, u16)>,
    /// The docked terminal's inside (rows, cols) as last drawn.
    dock_size: std::cell::Cell<(u16, u16)>,
    /// The dock's edge is being dragged.
    dragging_dock: bool,
    /// A passing word under the pane, not an error: "copied".
    notice: String,
    /// A scrollbar of the changed files is being dragged.
    dragging_bar: Option<bars::Bar>,
    /// Every key of the place, on `?`, filling the pane.
    help: bool,
    /// The log the Docker tab shows, and how.
    docker: docker_log::DockerLog,
    /// The Docker or Notes list, read off the loop.
    listing: super::in_flight::InFlight<Result<serde_json::Value, String>>,
    /// The row the list read off the loop is to land on: the one picked last run.
    wanted: Option<String>,
    /// The row whose dock or logs are fetched once it stays picked.
    settle: super::settle::Settle<String>,
    /// A container's logs, for the row they were read for.
    logs_in: super::in_flight::Latest<(String, Result<Vec<Line<'static>>, String>)>,
    /// A container being started, stopped or restarted.
    acted: super::in_flight::Latest<Result<(), String>>,
}

impl Panel {
    /// Opens the tab and starts reading it; the first frame does not wait
    /// for the list.
    pub(super) async fn open(tab: Tab, cwd: &str) -> Panel {
        let mut panel = Panel::new(tab, cwd);
        panel.first_read().await;
        panel
    }

    pub(super) fn new(tab: Tab, cwd: &str) -> Panel {
        Panel {
            tab,
            cwd: cwd.to_string(),
            entries: Vec::new(),
            browser: Browser::default(),
            detail: detail::Detail::default(),
            status: String::new(),
            tasks: (tab == Tab::Tasks).then(TasksState::new),
            notes: (tab == Tab::Notes).then(notes_state::NotesState::default),
            jira: (tab == Tab::Jira).then(jira_tab::opened_state),
            rules: (tab == Tab::Rules).then(rules_tab::RulesState::default),
            pane: std::cell::Cell::new((0, 0)),
            dock_size: std::cell::Cell::new((0, 0)),
            dragging_dock: false,
            notice: String::new(),
            dragging_bar: None,
            help: false,
            docker: docker_log::DockerLog::default(),
            listing: Default::default(),
            wanted: None,
            settle: Default::default(),
            logs_in: Default::default(),
            acted: Default::default(),
        }
    }

    fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.browser.selected)
    }

    /// Fetches the list again, keeping the selection on the same row. The
    /// detail is fetched only when that row is gone: a diff or a log is not
    /// worth asking for every two seconds.
    /// `force` is the user asking; the tick reads Tasks less often, since each
    /// read runs several `git`s per task.
    pub(super) async fn refresh(&mut self, force: bool) {
        // Tasks are read in the background; `rows_arrived` takes it from there.
        if let Some(tasks) = &mut self.tasks {
            if tasks.due(force) {
                tasks.start_fetch(&self.cwd);
            }
            return;
        }
        // Jira is read in the background too; `jira_arrived` takes it on.
        if self.jira_refresh(force) {
            return;
        }
        // The tick reads Docker and Notes off the loop: `docker ps` on it
        // stopped the panel every two seconds.
        if !force {
            self.start_listing();
            return;
        }
        self.list_now().await;
    }

    /// Keeps the selection on the row it was on after the list changed, and
    /// shows that row's detail again.
    async fn reselect(&mut self, previous: Option<String>) {
        self.browser.selected = listing::reselect(&self.entries, previous.as_deref(), self.browser.selected);
        let moved = self.selected().map(|entry| entry.key.clone()) != previous;
        // A task's changes are read with its list, as the app re-reads them
        // every few seconds: they change while you work.
        if moved || self.tasks.is_some() {
            self.load_detail().await;
        }
    }

    /// Lays the Tasks rail out again from its rows: after a read, a pull
    /// request coming in, the filter changing or a project folding.
    pub(super) fn rebuild(&mut self) {
        let Some(tasks) = &self.tasks else { return };
        self.entries = tasks.entries(&tasks.grouped());
    }

    pub(super) async fn key(&mut self, key: KeyEvent, width: &mut u16, restored: &mut u16) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        // A passing word lasts until the next press, a key's as a click's.
        self.notice.clear();
        if self.deleting_key(key) || self.naming_key(key) || self.adding_key(key).await || self.search_key(key) || self.help_key(key) || self.notes_key(key).await || self.rules_key(key).await || self.jira_key(key).await {
            return;
        }
        if let Some(tasks) = self.tasks.as_mut().filter(|tasks| tasks.typing) {
            tasks.filter_key(key.code);
            self.rebuild();
            self.browser.selected = listing::reselect(&self.entries, None, self.browser.selected);
            return;
        }
        if let Some(tasks) = self.tasks.as_mut().filter(|tasks| tasks.focus_changes) {
            tasks.changes.selection = None;
            if tasks.changes_key(key, self.pane.get().0) {
                tasks.changes.spot = None;
                self.keep_cursor_in_view();
                return;
            }
        }
        // A log opened on its end is past it until laid out: the first PageUp
        // has to start from what is on screen.
        self.clamp_scroll();
        if let Some(moved) = self.browser.key(key.code, self.entries.len()) {
            if moved {
                self.load_detail().await;
            }
            self.clamp_scroll();
            return;
        }
        let is_docker_key = self.tab == Tab::Docker && self.docker_key(key.code).await;
        if is_docker_key {
            return;
        }
        match (self.tab, key.code) {
            // From the code, → goes on to the task's terminal, as ← goes back
            // to the tasks.
            (Tab::Tasks, KeyCode::Right) if self.tasks.as_ref().is_some_and(|tasks| tasks.focus_changes) => self.focus_dock(),
            (Tab::Tasks, KeyCode::Right | KeyCode::Enter) => {
                if let Some(tasks) = &mut self.tasks {
                    tasks.focus_changes = true;
                }
            }
            (Tab::Tasks, KeyCode::Char('n')) => self.start_naming(),
            (Tab::Tasks, KeyCode::Char('a')) => self.start_adding(),
            (Tab::Tasks, KeyCode::Char('d')) => self.start_deleting(),
            (Tab::Tasks, KeyCode::Char('/')) => {
                if let Some(tasks) = &mut self.tasks {
                    tasks.typing = true;
                }
            }
            (Tab::Tasks, KeyCode::Char('t')) => {
                if let Some(tasks) = &mut self.tasks {
                    if let Err(message) = tasks.dock.enter(None).await {
                        self.status = message;
                    }
                }
            }
            (Tab::Tasks, KeyCode::Char(key @ ('+' | '[' | ']'))) => self.task_terminals_key(key).await,
            (Tab::Tasks, KeyCode::Char('T')) => {
                if let Some(tasks) = &mut self.tasks {
                    tasks.dock.open = !tasks.dock.open;
                }
            }
            (_, KeyCode::Char('u')) => {
                self.refresh(true).await;
                self.load_detail().await;
            }
            (_, KeyCode::Char('b')) => *width = toggle_sidebar(*width, restored),
            _ => {}
        }
    }

    pub(super) async fn mouse(&mut self, rail: RailMouse<'_>, mouse: MouseEvent) {
        let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let dock_left = self.dock_left(rail.total);
        self.blur_dock(mouse, dock_left);
        // The bars first: the pane's right border is also the dock's edge.
        self.notice.clear();
        if self.click_picker(mouse, *rail.width).await || self.drag_bars(mouse, *rail.width) || self.drag_dock(mouse, dock_left, rail.total) || self.select_code(mouse, *rail.width) {
            return;
        }
        if (self.tasks.is_some() && self.click_naming(mouse, *rail.width, rail.height)) || self.click_new_note(mouse, *rail.width, rail.height) || self.jira_click(mouse, *rail.width) {
            return;
        }
        if is_click && mouse.column >= dock_left {
            self.click_dock(mouse.column - dock_left, mouse.row, (rail.total - dock_left, rail.height)).await;
            return;
        }
        let on_changes = self.tasks.is_some() && browse::on_detail(mouse.column, *rail.width);
        if on_changes && is_click {
            self.click_changes(mouse.row);
            return;
        }
        match rail.handle(mouse) {
            Some(RailClick::Select(index)) => {
                if self.browser.select(index, self.entries.len()) {
                    self.load_detail().await;
                }
            }
            Some(RailClick::Group(group)) => {
                if let Some(tasks) = &mut self.tasks {
                    let grouped = tasks.grouped();
                    tasks.toggle(&grouped, group);
                }
            }
            _ => {}
        }
    }

    /// The wheel scrolls the detail under the pointer, looks back in the
    /// docked terminal, or walks the rail.
    pub(super) async fn wheel(&mut self, column: u16, (sidebar_width, total): (u16, u16), step: i16) {
        let over_dock = column >= self.dock_left(total);
        if let (true, Some(tasks)) = (over_dock, &mut self.tasks) {
            tasks.dock.scroll_back(-i32::from(step));
            return;
        }
        if browse::on_detail(column, sidebar_width) && self.jira_wheel(step) {
            return;
        }
        if browse::on_detail(column, sidebar_width) {
            self.clamp_scroll();
            self.browser.scroll_by(i32::from(step));
            self.clamp_scroll();
            return;
        }
        let index = self.browser.selected.saturating_add_signed(isize::from(step));
        if self.browser.select(index, self.entries.len()) {
            self.load_detail().await;
        }
    }

    pub(super) fn rows(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn draw(&self, frame: &mut ratatui::Frame, area: Rect, sidebar_width: u16) {
        let focus_changes = self.tasks.as_ref().is_some_and(|tasks| tasks.focus_changes);
        let (title, empty) = match self.tab {
            Tab::Tasks => (t("TAREAS"), t("No hay tareas")),
            Tab::Docker => ("DOCKER", t("No hay contenedores")),
            Tab::Jira => ("JIRA", t("Sin cuentas (a para añadir)")),
            Tab::Rules => (t("REGLAS"), t("No hay reglas")),
            _ => ("NOTES", t("No hay notas")),
        };
        let hint = super::shortcuts::hint(self.place(focus_changes));
        let own_title = self.jira_title().or_else(|| self.live_title());
        let is_loading = self.tasks.as_ref().is_some_and(TasksState::loading) || self.jira.as_ref().is_some_and(|jira| jira.loading);
        let empty = if is_loading { t("Cargando…") } else { empty };
        let items: Vec<SidebarItem> = self.entries.iter().map(|entry| entry.item.clone()).collect();
        let grouped = self.tasks.as_ref().map(TasksState::grouped);
        let note_groups = self.note_groups();
        let groups = match (&self.tasks, &grouped) {
            (Some(tasks), Some(grouped)) => tasks::rail_groups(grouped, tasks.folded()),
            _ if self.rules.is_some() => self.rule_groups(),
            _ => note_tab::rail_groups(&note_groups),
        };
        let header = self.rail_header();
        // The bars span the rail inside its borders.
        let footer = self.footer(sidebar_width.saturating_sub(2));
        // The dock takes the right edge; the rest is laid out as on any tab.
        let dock_width = area.width.saturating_sub(self.dock_left(area.width));
        let [area, dock_area] = Layout::horizontal([Constraint::Min(1), Constraint::Length(dock_width)]).areas(area);
        if let Some(tasks) = &self.tasks {
            let inner = tasks.dock.inner(dock_area);
            self.dock_size.set((inner.height, inner.width));
            tasks.dock.draw(frame, dock_area);
        }
        // Inside the pane's borders, and above the status line when there is one.
        let pane_width = area.width.saturating_sub(sidebar_width).saturating_sub(2);
        let pane_height = area.height.saturating_sub(2 + u16::from(!self.status.is_empty()));
        self.pane.set((pane_width, pane_height));
        let (detail, scroll) = self.detail_lines(pane_width, pane_height, focus_changes);
        let (down, across) = self.reaches();
        let bar = self.tasks.as_ref().and_then(|tasks| tasks.search.as_ref()).map(CodeSearch::bar);
        let view = View {
            title,
            items: &items,
            empty,
            pane_title: own_title.as_deref().or_else(|| self.selected().map(|entry| entry.item.label.as_str())).unwrap_or(""),
            // The search box, or a passing word, stands in for the keys.
            hint: match (&bar, self.notice.is_empty()) {
                (Some(bar), _) => bar,
                (None, true) => hint,
                (None, false) => &self.notice,
            },
            detail,
            status: &self.status,
            groups: &groups,
            header: &header,
            footer: &footer,
            wrap: self.tasks.is_none(),
            focused: focus_changes || self.jira_pane_focused(),
            scroll,
            down,
            across,
        };
        browse::draw(frame, area, sidebar_width, &self.browser, view);
    }
}
