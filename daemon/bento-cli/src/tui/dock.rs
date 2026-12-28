//! The terminal docked to the right of the Tasks tab, as in the app: the
//! selected task's terminal, folding into a stub. Watching it never resizes
//! it; using it (typing) claims it at this dock's size, the rule every client
//! follows for a terminal open in several places.

use crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use super::terminals::Preview;
use crate::i18n::{t, tf};

const DIM: Style = Style::new().fg(Color::DarkGray);
const FOCUSED: Style = Style::new().fg(Color::Indexed(4));
/// Folded, the dock is a stub with its chevron, like a folded rail.
const FOLDED_WIDTH: u16 = 3;
/// Open, it takes this share of the screen, never less than `MIN_WIDTH`.
const SHARE_PERCENT: u16 = 35;
const MIN_WIDTH: u16 = 30;
/// Dragged wider, it stops here: the tasks and their files keep the rest.
const MAX_SHARE_PERCENT: u16 = 70;

pub(super) struct Dock {
    pub(super) open: bool,
    /// The width the user dragged it to, if they did.
    pub(super) chosen: Option<u16>,
    /// Keys go to the terminal.
    pub(super) focused: bool,
    /// The task whose terminal is shown.
    path: String,
    /// Every terminal of that task (`task_terminals`), and which is shown.
    pub(super) ids: Vec<String>,
    pub(super) index: usize,
    terminal: Option<Preview>,
}

/// The task's own terminal in `terminals.list`: the one opened for it, with
/// its scope — not any that happens to be in its folder, which may be a
/// general one someone `cd`ed into.
#[cfg(test)]
pub(super) fn task_terminal(list: &serde_json::Value, path: &str) -> Option<String> {
    task_terminals(list, path).into_iter().next()
}

/// Every terminal of the task at `path`, in the list's order: a task can
/// have several (the app lists them all), by the core's rule (`belongs`).
pub(super) fn task_terminals(list: &serde_json::Value, path: &str) -> Vec<String> {
    let terminals = list.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut ids = Vec::new();
    for item in terminals {
        if !bento_core::belongs(scope_of(item), Some(path)) {
            continue;
        }
        if let Some(id) = item.get("pty_id").and_then(serde_json::Value::as_str) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// The terminal `step` places from `index` among `len`, going round.
pub(super) fn next_index(index: usize, len: usize, step: i32) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as i64;
    ((index as i64 + step as i64).rem_euclid(len)) as usize
}

/// Whether a terminal in `terminals.list` belongs in the general lists: it
/// was not opened for something else (a task's dock).
pub(super) fn is_general(item: &serde_json::Value) -> bool {
    bento_core::belongs(scope_of(item), None)
}

fn scope_of(item: &serde_json::Value) -> Option<&str> {
    item.get("scope").and_then(serde_json::Value::as_str)
}

/// The dock's width on a screen `total` columns wide.
pub(super) fn width(open: bool, total: u16, chosen: Option<u16>) -> u16 {
    if !open {
        return FOLDED_WIDTH;
    }
    let max = (total * MAX_SHARE_PERCENT / 100).max(MIN_WIDTH);
    chosen.unwrap_or(total * SHARE_PERCENT / 100).clamp(MIN_WIDTH, max)
}

/// The width the dock takes when its edge is dragged to `column`.
pub(super) fn dragged_width(column: u16, total: u16) -> u16 {
    total.saturating_sub(column).max(MIN_WIDTH)
}

/// Whether a click at `column` grabbed the dock's edge, which starts at `left`.
pub(super) fn grabs_edge(column: u16, left: u16) -> bool {
    column + 1 >= left && column <= left + 1
}

/// Whether a click at `column` fell outside a dock that starts at `left`:
/// on the rail or the code, not on the dock nor on its edge (grabbing that
/// resizes it).
pub(super) fn is_outside(column: u16, left: u16) -> bool {
    !grabs_edge(column, left) && column < left
}

/// Whether a click at (`column`, `row`) of the dock hit its chevron, which
/// sits at the top left, by the title.
pub(super) fn on_chevron(column: u16, row: u16) -> bool {
    row == 0 && column < FOLDED_WIDTH
}

impl Dock {
    pub(super) fn new() -> Self {
        Self { open: true, chosen: None, focused: false, path: String::new(), ids: Vec::new(), index: 0, terminal: None }
    }

    /// Shows the terminal of the task at `path`, if it has one open. Another
    /// task drops the one being watched; the same task keeps it.
    pub(super) async fn show(&mut self, path: &str) {
        if self.path == path && self.terminal.is_some() {
            return;
        }
        let same_task = self.path == path;
        self.path = path.to_string();
        self.focused = false;
        let list = crate::request_data(serde_json::json!({ "id": "1", "cmd": "terminals.list" })).await.unwrap_or_default();
        self.ids = task_terminals(&list, path);
        if !same_task || self.index >= self.ids.len() {
            self.index = 0;
        }
        self.terminal = match self.ids.get(self.index) {
            Some(id) => Preview::open(id).await,
            None => None,
        };
    }

    /// Shows the task's next (`step` 1) or previous (-1) terminal. False when
    /// it has fewer than two.
    pub(super) async fn cycle(&mut self, step: i32) -> bool {
        if self.ids.len() < 2 {
            return false;
        }
        self.index = next_index(self.index, self.ids.len(), step);
        self.focused = false;
        self.terminal = Preview::open(&self.ids[self.index]).await;
        true
    }

    /// Whether it is on the task at `path`.
    pub(super) fn is_on(&self, path: &str) -> bool {
        self.path == path
    }

    /// Drops the connection to the shown terminal, not the terminal: `show`
    /// connects again.
    pub(super) fn let_go(&mut self) {
        self.terminal = None;
        self.focused = false;
    }

    /// Goes into the task's terminal, opening one in its folder if it has none.
    pub(super) async fn enter(&mut self, shell: Option<&str>) -> Result<(), String> {
        self.open = true;
        if self.terminal.is_none() {
            let id = self.open_for_task(shell).await.map_err(|error| tf("No se pudo abrir: {error}", &[("error", &error)]))?;
            self.terminal = Preview::open(&id).await;
        }
        self.focused = self.terminal.is_some();
        Ok(())
    }

    /// Opens a terminal in the task's folder, marked as the task's, so it
    /// shows here and in the app's dock but in no general list.
    async fn open_for_task(&self, shell: Option<&str>) -> std::io::Result<String> {
        let mut body = serde_json::json!({ "id": "1", "cmd": "terminal.open", "cwd": self.path, "scope": bento_core::task_scope(&self.path) });
        if let Some(shell) = shell {
            body["shell"] = serde_json::json!(shell);
        }
        let data = crate::request_data(body).await?;
        Ok(data.get("pty_id").and_then(serde_json::Value::as_str).unwrap_or_default().to_string())
    }

    /// Keeps the terminal at the dock's inside while it is the one in use.
    pub(super) fn fit(&mut self, rows: u16, cols: u16) {
        let Some(terminal) = self.terminal.as_mut().filter(|_| self.focused) else { return };
        if terminal.session.own_size() != (rows, cols) {
            terminal.session.resize(rows, cols);
        }
    }

    pub(super) fn has_terminal(&self) -> bool {
        self.terminal.is_some()
    }

    /// Hands it the keyboard, unfolded, when the task has a terminal open:
    /// an arrow key does not start a shell. False when there is none.
    pub(super) fn focus(&mut self) -> bool {
        if !self.has_terminal() {
            return false;
        }
        self.open = true;
        self.focused = true;
        true
    }

    pub(super) fn key(&self, key: KeyEvent) {
        if let Some(terminal) = &self.terminal {
            terminal.session.send_key(key);
        }
    }

    pub(super) fn paste(&self, text: &str) {
        if let Some(terminal) = &self.terminal {
            terminal.session.paste(text, terminal.screen.wants_bracketed_paste());
        }
    }

    pub(super) fn scroll_back(&mut self, lines: i32) {
        if let Some(terminal) = &mut self.terminal {
            terminal.screen.scroll_back(lines);
        }
    }

    /// The next thing the terminal does. Nothing to wait for without one.
    pub(super) async fn changed(&mut self) {
        let Some(terminal) = &mut self.terminal else { return std::future::pending().await };
        tokio::select! {
            event = terminal.session.events_rx.recv() => match event {
                // With what already arrived after it: one redraw for all of it.
                Some(event) => terminal.session.apply_waiting(event, &mut terminal.screen),
                None => self.closed(),
            },
            _ = &mut terminal.session.exit_rx => self.closed(),
        }
    }

    fn closed(&mut self) {
        self.terminal = None;
        self.focused = false;
    }

    /// The inside of the dock drawn at `area`: where the terminal goes.
    pub(super) fn inner(area: Rect) -> Rect {
        Block::default().borders(Borders::ALL).inner(area)
    }

    pub(super) fn draw(&self, frame: &mut ratatui::Frame, area: Rect) {
        let border = if self.focused { FOCUSED } else { DIM };
        let block = Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(border);
        if !self.open {
            frame.render_widget(block.title(Line::from(Span::styled("‹", DIM))), area);
            return;
        }
        let has_several = self.ids.len() > 1;
        let name = if has_several { format!("TERMINAL {}/{}", self.index + 1, self.ids.len()) } else { "TERMINAL".to_string() };
        let hint = if self.focused { t(" · F12 salir") } else { "" };
        let switch = if has_several && !self.focused { t(" · [ ] cambiar") } else { "" };
        let title = Line::from(vec![
            Span::styled("› ", DIM),
            Span::styled(name, Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(hint, DIM),
            Span::styled(switch, DIM),
        ]);
        let inner = block.inner(area);
        frame.render_widget(block.title(title), area);
        let Some(terminal) = &self.terminal else {
            let hint = Paragraph::new(Line::from(Span::styled(t("t abre una terminal en esta tarea"), DIM)));
            frame.render_widget(hint, inner);
            return;
        };
        terminal.screen.render(frame, inner);
        let cursor = terminal.screen.cursor_in(inner).filter(|_| self.focused);
        if let Some(position) = cursor {
            frame.set_cursor_position(position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn painted(dock: &Dock, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| dock.draw(frame, frame.area())).unwrap();
        crate::tui::test_screen::lines(terminal.backend().buffer(), width, height)
    }

    fn list() -> serde_json::Value {
        serde_json::json!([
            { "pty_id": "pty-1", "cwd": "/r/deitu-1646", "scope": null },
            { "pty_id": "pty-2", "cwd": "/r/deitu-1646", "scope": "task:/r/deitu-1646" },
            { "pty_id": "pty-3", "cwd": "/home" },
        ])
    }

    #[test]
    fn a_task_s_terminal_is_the_one_opened_for_it_not_one_in_its_folder() {
        assert_eq!(task_terminal(&list(), "/r/deitu-1646/").as_deref(), Some("pty-2"));
        assert_eq!(task_terminal(&list(), "/r/deitu"), None);
    }

    #[test]
    fn only_terminals_opened_for_nothing_in_particular_are_general() {
        let general: Vec<bool> = list().as_array().unwrap().iter().map(is_general).collect();
        assert_eq!(general, [true, false, true], "a missing scope is a terminal from before scopes");
    }

    /// A task can have several terminals (the app lists them all); the dock
    /// showed only the first, with no way to reach the others.
    #[test]
    fn every_terminal_of_a_task_is_listed_in_order() {
        let list = serde_json::json!([
            { "pty_id": "pty-a", "scope": "task:/r/t" },
            { "pty_id": "pty-b", "scope": null },
            { "pty_id": "pty-c", "scope": "task:/r/other" },
            { "pty_id": "pty-d", "scope": "task:/r/t" },
        ]);
        assert_eq!(task_terminals(&list, "/r/t"), ["pty-a", "pty-d"]);
        assert!(task_terminals(&list, "/r/none").is_empty());
    }

    #[test]
    fn moving_between_a_task_s_terminals_goes_round() {
        assert_eq!(next_index(0, 3, 1), 1);
        assert_eq!(next_index(2, 3, 1), 0);
        assert_eq!(next_index(0, 3, -1), 2);
        assert_eq!(next_index(0, 0, 1), 0);
    }

    #[test]
    fn with_several_terminals_the_title_says_which_one_and_how_to_move() {
        let mut dock = Dock::new();
        dock.ids = vec!["pty-a".into(), "pty-b".into(), "pty-c".into()];
        dock.index = 1;
        let top = painted(&dock, 60, 5)[0].clone();
        assert!(top.contains("TERMINAL 2/3"), "{top}");
        assert!(top.contains("[ ]"), "{top}");

        dock.ids.truncate(1);
        dock.index = 0;
        let top = painted(&dock, 60, 5)[0].clone();
        assert!(!top.contains("1/1") && !top.contains("[ ]"), "one terminal needs no counter: {top}");
    }

    #[test]
    fn with_no_terminal_there_is_nothing_to_go_into() {
        let mut dock = Dock::new();
        dock.open = false;
        assert!(!dock.focus());
        assert!(!dock.focused && !dock.open, "left as it was");
    }

    #[test]
    fn a_click_left_of_the_dock_and_its_edge_is_outside() {
        assert!(is_outside(10, 60), "on the code");
        assert!(!is_outside(59, 60), "on the edge, to resize it");
        assert!(!is_outside(60, 60) && !is_outside(70, 60), "on the dock");
    }

    #[test]
    fn open_it_takes_a_share_of_the_screen_and_folded_a_stub() {
        assert_eq!(width(true, 200, None), 70);
        assert_eq!(width(true, 60, None), MIN_WIDTH);
        assert_eq!(width(false, 200, None), FOLDED_WIDTH);
    }

    #[test]
    fn a_width_the_user_dragged_to_is_kept_but_never_past_the_limits() {
        assert_eq!(width(true, 200, Some(120)), 120);
        assert_eq!(width(true, 200, Some(190)), 140, "the panel keeps a share of the screen");
        assert_eq!(width(true, 200, Some(5)), MIN_WIDTH);
        assert_eq!(width(false, 200, Some(120)), FOLDED_WIDTH, "folded is folded");
    }

    #[test]
    fn dragging_the_edge_to_a_column_leaves_the_dock_from_there_to_the_end() {
        assert_eq!(dragged_width(80, 200), 120);
        assert_eq!(dragged_width(199, 200), MIN_WIDTH);
    }

    #[test]
    fn its_edge_is_its_first_column_with_one_of_slack() {
        assert!(grabs_edge(130, 130));
        assert!(grabs_edge(129, 130));
        assert!(!grabs_edge(132, 130));
        assert!(!grabs_edge(100, 130));
    }

    #[test]
    fn without_a_terminal_it_says_how_to_open_one() {
        let screen = painted(&Dock::new(), 40, 8).join("\n");
        assert!(screen.contains("TERMINAL"));
        assert!(screen.contains("t abre una terminal"), "{screen}");
    }

    #[test]
    fn folded_it_is_only_its_chevron() {
        let dock = Dock { open: false, ..Dock::new() };
        let screen = painted(&dock, 3, 6);
        assert!(screen[0].contains('‹'), "{screen:?}");
        assert!(!screen.join("").contains("TERMINAL"));
    }
}
