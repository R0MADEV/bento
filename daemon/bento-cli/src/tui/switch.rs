//! Moving between the bar's tabs, and into a terminal opened from another
//! tab. Kept apart from the loop in `mod.rs`, which is over its size budget.

use ratatui::layout::Rect;

use super::nav::Tab;
use super::review::ReviewState;
use super::{panels, terminals, Mode};

/// Where a press of the left button fell inside the terminal drawn at
/// `area`, counted from its corner as the program counts; None elsewhere.
pub(super) fn press_in(mouse: crossterm::event::MouseEvent, area: Rect) -> Option<(u16, u16)> {
    use crossterm::event::{MouseButton, MouseEventKind};
    let is_press = mouse.kind == MouseEventKind::Down(MouseButton::Left);
    let is_inside = area.contains(ratatui::layout::Position::new(mouse.column, mouse.row));
    (is_press && is_inside).then(|| (mouse.column - area.x, mouse.row - area.y))
}

/// A click on the terminal shown in the list goes into it, as clicking a
/// terminal does in the app; the click itself reaches the program when it
/// takes the mouse (herdr's own lists, vim), so one click picks there too.
/// None when the click was not on it.
pub(super) async fn click_preview(
    mouse: crossterm::event::MouseEvent,
    area: Rect,
    item: Option<&terminals::TerminalInfo>,
    preview: Option<&terminals::Preview>,
) -> Option<Result<Mode, String>> {
    use crossterm::event::{MouseButton, MouseEventKind};
    let (column, row) = press_in(mouse, area)?;
    let item = item?;
    let wants_mouse = preview.is_some_and(|shown| shown.pty_id == item.pty_id && shown.screen.wants_mouse());
    let mode = match terminals::attach_to(&item.pty_id, area).await {
        Ok(mode) => mode,
        Err(message) => return Some(Err(message)),
    };
    if let (Mode::Attached(attached), true) = (&mode, wants_mouse) {
        for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)] {
            if let Some(bytes) = super::screen::encode_mouse(kind, column, row) {
                attached.session.write(bytes);
            }
        }
    }
    Some(Ok(mode))
}

/// The panels of tabs left, each as it was left: the task picked, its files
/// open, the scroll. Coming back to a tab finds it there instead of a new one.
pub(super) struct Shelf<P> {
    kept: Vec<(Tab, P)>,
}

impl<P> Default for Shelf<P> {
    fn default() -> Self {
        Self { kept: Vec::new() }
    }
}

impl<P> Shelf<P> {
    pub(super) fn put(&mut self, tab: Tab, panel: P) {
        self.kept.retain(|(kept, _)| *kept != tab);
        self.kept.push((tab, panel));
    }

    pub(super) fn take(&mut self, tab: Tab) -> Option<P> {
        let index = self.kept.iter().position(|(kept, _)| *kept == tab)?;
        Some(self.kept.swap_remove(index).1)
    }
}

/// The mode a tab of the bar opens in. `leaving` is the mode it replaces: a
/// panel goes on the shelf, to be found again as it was.
pub(super) async fn enter(tab: Tab, review: &mut ReviewState, cwd: &str, shelf: &mut Shelf<Box<panels::Panel>>, leaving: Mode) -> Mode {
    if let Mode::Panel(mut panel) = leaving {
        panel.shelve();
        shelf.put(panel.tab, panel);
    }
    match tab {
        Tab::Terminals => Mode::List,
        Tab::Review => {
            review.enter();
            Mode::Review
        }
        other => match shelf.take(other) {
            Some(mut panel) => {
                panel.resume().await;
                Mode::Panel(panel)
            }
            None => Mode::Panel(Box::new(panels::Panel::open(other, cwd).await)),
        },
    }
}

/// The Tasks tab on task `task`, its terminal `pty` shown and gone into: where
/// a review opened in a terminal goes on.
pub(super) async fn to_task_terminal((task, pty): (&str, &str), review: &mut ReviewState, cwd: &str, shelf: &mut Shelf<Box<panels::Panel>>, leaving: Mode) -> Mode {
    let mut mode = enter(Tab::Tasks, review, cwd, shelf, leaving).await;
    if let Mode::Panel(panel) = &mut mode {
        panel.want_terminal(task, pty).await;
    }
    mode
}

/// Opens a terminal in `cwd` and goes into it, its row selected. None when
/// the new row could not be found, which leaves the panel where it was.
pub(super) async fn open_and_attach(
    cwd: &str,
    shell: Option<&str>,
    area: Rect,
    items: &mut Vec<terminals::TerminalInfo>,
    selected: &mut usize,
) -> Result<Option<Mode>, String> {
    let (fetched, index) = terminals::new_agent(cwd, shell).await?;
    *items = fetched;
    let Some(item) = index.and_then(|index| items.get(index)) else { return Ok(None) };
    *selected = index.unwrap_or(*selected);
    terminals::attach_to(&item.pty_id, area).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }
    }

    #[test]
    fn a_press_on_the_terminal_lands_where_the_program_counts_it() {
        let area = Rect::new(30, 2, 80, 20);
        let press = |column, row| press_in(mouse(MouseEventKind::Down(MouseButton::Left), column, row), area);
        assert_eq!(press(30, 2), Some((0, 0)), "its corner");
        assert_eq!(press(45, 10), Some((15, 8)));
        assert_eq!(press(29, 10), None, "on the rail");
        assert_eq!(press(110, 10), None, "past its right edge");
        assert_eq!(press_in(mouse(MouseEventKind::Up(MouseButton::Left), 45, 10), area), None, "a release is not a press");
        assert_eq!(press_in(mouse(MouseEventKind::Down(MouseButton::Right), 45, 10), area), None);
    }

    #[test]
    fn a_tab_left_comes_back_as_it_was_left() {
        let mut shelf = Shelf::default();
        shelf.put(Tab::Tasks, "tasks on feat/x");
        shelf.put(Tab::Docker, "docker");
        assert_eq!(shelf.take(Tab::Tasks), Some("tasks on feat/x"));
        assert_eq!(shelf.take(Tab::Tasks), None, "taken, it is no longer on the shelf");
        assert_eq!(shelf.take(Tab::Notes), None);
    }

    #[test]
    fn leaving_a_tab_again_keeps_only_its_latest_state() {
        let mut shelf = Shelf::default();
        shelf.put(Tab::Tasks, "old");
        shelf.put(Tab::Tasks, "new");
        assert_eq!(shelf.take(Tab::Tasks), Some("new"));
        assert_eq!(shelf.take(Tab::Tasks), None);
    }
}
