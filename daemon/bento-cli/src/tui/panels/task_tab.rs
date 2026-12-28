//! The Tasks tab's own handling on the shared panel: the docked terminal
//! (its keys, size, edge and clicks) and the changed files' clicks and
//! scroll. Apart from `panels.rs` so the shared panel stays within its budget.

use crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};

use super::super::dock;
use super::super::dock_list;
use super::super::terminals;
use super::Panel;
use crate::i18n::t;

impl Panel {
    pub(in crate::tui) fn dock_focused(&self) -> bool {
        self.tasks.as_ref().is_some_and(|tasks| tasks.dock.focused)
    }

    /// A key for the docked terminal: F12 hands the keyboard back.
    pub(in crate::tui) fn dock_key(&mut self, key: KeyEvent) {
        let Some(tasks) = &mut self.tasks else { return };
        if terminals::is_detach_key(key) {
            tasks.dock.focused = false;
            return;
        }
        tasks.dock.key(key);
    }

    /// A paste: to the docked terminal in use, or into the box being typed
    /// in, whole; with neither, it presses nothing.
    /// The task's terminals: `+` opens one more (as the app's "+ Nuevo
    /// agente"), `]` and `[` go through those it has.
    pub(super) async fn task_terminals_key(&mut self, key: char) {
        let Some(tasks) = &mut self.tasks else { return };
        match key {
            '+' => {
                if let Err(message) = tasks.dock.open_another(None).await {
                    self.status = message;
                }
            }
            ']' => {
                tasks.dock.cycle(1).await;
            }
            _ => {
                tasks.dock.cycle(-1).await;
            }
        }
    }

    pub(in crate::tui) async fn paste(&mut self, text: &str, width: &mut u16, restored: &mut u16) {
        if self.dock_focused() {
            if let Some(tasks) = &self.tasks {
                tasks.dock.paste(text);
            }
            return;
        }
        if !self.typing() {
            return;
        }
        for c in crate::tui::rail::pasted_line(text).chars() {
            self.key(crossterm::event::KeyCode::Char(c).into(), width, restored).await;
        }
    }

    /// Keeps the docked terminal at the dock's size while it is in use.
    pub(in crate::tui) fn fit_dock(&mut self) {
        // Drawn, the pane's size is known: logs opened on their end keep a
        // real line there, so the wheel up moves from the first turn.
        if self.tasks.is_none() {
            self.clamp_scroll();
        }
        let (rows, cols) = self.dock_size.get();
        if let Some(tasks) = &mut self.tasks {
            tasks.dock.fit(rows, cols);
        }
    }

    /// Where the dock starts on a screen `total` wide; the screen's end when
    /// there is none (every tab but Tasks).
    pub(super) fn dock_left(&self, total: u16) -> u16 {
        match &self.tasks {
            Some(tasks) => total.saturating_sub(dock::width(tasks.dock.open, total, tasks.dock.chosen)),
            None => total,
        }
    }

    /// Dragging the dock's left edge resizes it, as the rail's divider does.
    /// True when the event was that.
    pub(super) fn drag_dock(&mut self, mouse: MouseEvent, dock_left: u16, total: u16) -> bool {
        let Some(tasks) = &mut self.tasks else { return false };
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if tasks.dock.open && dock::grabs_edge(mouse.column, dock_left) => {
                self.dragging_dock = true;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dragging_dock => {
                tasks.dock.chosen = Some(dock::dragged_width(mouse.column, total));
            }
            MouseEventKind::Up(MouseButton::Left) if self.dragging_dock => self.dragging_dock = false,
            _ => return false,
        }
        true
    }

    /// → from the code: into the task's terminal, or a word on how to open
    /// one when it has none.
    /// Picks task `task` and, in its dock, terminal `pty`, gone into. The task
    /// may be new: the list is read again and lands on it.
    pub(in crate::tui) async fn want_terminal(&mut self, task: &str, pty: &str) {
        let Some(tasks) = &mut self.tasks else { return };
        tasks.wanted = Some(task.to_string());
        tasks.dock.wanted = Some(pty.to_string());
        tasks.focus_changes = false;
        self.refresh(true).await;
    }

    pub(super) fn focus_dock(&mut self) {
        let Some(tasks) = &mut self.tasks else { return };
        if !tasks.dock.focus() {
            self.notice = t("Esta tarea no tiene terminal · t abre una").into();
        }
    }

    /// A click outside the dock takes the keyboard back from its terminal,
    /// as clicking elsewhere does in the app.
    pub(super) fn blur_dock(&mut self, mouse: MouseEvent, dock_left: u16) {
        let is_click_outside = mouse.kind == MouseEventKind::Down(MouseButton::Left) && dock::is_outside(mouse.column, dock_left);
        if let Some(tasks) = self.tasks.as_mut().filter(|_| is_click_outside) {
            tasks.dock.focused = false;
        }
    }

    /// A click on the dock: its chevron folds it, one on its list of the
    /// task's terminals shows that one or opens another, anywhere else goes
    /// into the terminal when there is one.
    pub(super) async fn click_dock(&mut self, column: u16, row: u16, (width, height): (u16, u16)) {
        let Some(tasks) = &mut self.tasks else { return };
        if dock::on_chevron(column, row) {
            tasks.dock.open = !tasks.dock.open;
            return;
        }
        let area = ratatui::layout::Rect { x: 0, y: 0, width, height };
        let hit = tasks.dock.open.then(|| tasks.dock.hit(area, column, row)).flatten();
        match hit {
            Some(dock_list::DockHit::Terminal(index)) => tasks.dock.pick(index).await,
            Some(dock_list::DockHit::New) => {
                if let Err(message) = tasks.dock.open_another(None).await {
                    self.status = message;
                }
            }
            None => tasks.dock.focused = tasks.dock.open && tasks.dock.has_terminal(),
        }
    }

    /// A click on the changed files puts the cursor on the file under it, and
    /// on its heading opens or closes it. The pane's first line sits under its
    /// top border.
    pub(super) fn click_changes(&mut self, row: u16) {
        let (width, _) = self.pane.get();
        let Some(tasks) = &mut self.tasks else { return };
        let line = usize::from(row.saturating_sub(1)) + usize::from(self.browser.scroll);
        let is_text = row > 0;
        let Some(file) = tasks.changes.file_at(width, line).filter(|_| is_text) else { return };
        tasks.changes.cursor = file;
        tasks.focus_changes = true;
        // Only the heading folds: a click on the code is to look at it.
        if tasks.changes.heading_at(width, line).is_some() {
            tasks.changes.toggle(file);
        }
    }

    /// A sideways swipe over the changed files pans their diffs.
    pub(super) fn pan(&mut self, mouse: crossterm::event::MouseEvent, sidebar_width: u16) {
        let Some(by) = crate::tui::changes::mouse_pan(mouse) else { return };
        let width = self.pane.get().0;
        let Some(tasks) = &mut self.tasks else { return };
        if crate::tui::browse::on_detail(mouse.column, sidebar_width) {
            tasks.changes.pan(by, width);
        }
    }

    /// Keeps the changed files from scrolling past their last line.
    pub(super) fn clamp_scroll(&mut self) {
        let Some(tasks) = &self.tasks else {
            self.browser.scroll = self.browser.scroll.min(self.detail_end());
            return;
        };
        let (width, height) = self.pane.get();
        let last = tasks.changes.len(width).saturating_sub(usize::from(height));
        self.browser.scroll = self.browser.scroll.min(u16::try_from(last).unwrap_or(u16::MAX));
    }

    /// Scrolls so the cursor's file heading is on screen.
    pub(super) fn keep_cursor_in_view(&mut self) {
        let (width, height) = self.pane.get();
        let Some(tasks) = &self.tasks else { return };
        let line = tasks.changes.cursor_line(width) as u16;
        let top = self.browser.scroll;
        let bottom = top + height.max(1);
        if line < top {
            self.browser.scroll = line;
        }
        if line >= bottom {
            self.browser.scroll = line + 1 - height.max(1);
        }
    }
}
