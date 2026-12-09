//! Picking code in the Tasks diff with the mouse: press on a line of code,
//! drag over the others, let go and it is on the clipboard. It stays inside
//! the pane and on the side it began, which the terminal's own selection,
//! running across the whole screen, cannot do. Apart from `panels.rs` to keep
//! it in budget.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::Panel;
use crate::tui::code_selection::{side_at, Selection};
use crate::tui::review::clipboard::copy_to_clipboard;
use crate::i18n::tf;

impl Panel {
    /// True when the event was picking code: a press on a line of code, or a
    /// drag or release after one. A press on a heading is not, and folds.
    pub(super) fn select_code(&mut self, mouse: MouseEvent, sidebar_width: u16) -> bool {
        let pressing = self.tasks.as_ref().is_some_and(|tasks| tasks.changes.press.is_some());
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.press_code(mouse, sidebar_width),
            MouseEventKind::Drag(MouseButton::Left) if pressing => {
                self.drag_code(mouse.row);
                true
            }
            MouseEventKind::Up(MouseButton::Left) if pressing => {
                self.release_code();
                true
            }
            _ => false,
        }
    }

    /// Line of the whole view under pane row `row`, its first line being row 1.
    fn view_line(&self, row: u16) -> usize {
        usize::from(self.browser.scroll) + usize::from(row.saturating_sub(1))
    }

    fn press_code(&mut self, mouse: MouseEvent, sidebar_width: u16) -> bool {
        let (width, height) = self.pane.get();
        let line = self.view_line(mouse.row);
        let Some(tasks) = &mut self.tasks else { return false };
        tasks.changes.selection = None;
        let is_inside = mouse.column > sidebar_width && mouse.column <= sidebar_width + width && (1..=height).contains(&mouse.row);
        let file = tasks.changes.file_at(width, line).filter(|_| is_inside);
        let Some(file) = file.filter(|_| tasks.changes.heading_at(width, line).is_none()) else { return false };
        tasks.changes.cursor = file;
        tasks.focus_changes = true;
        let side = side_at(tasks.changes.split, width, mouse.column - sidebar_width - 1);
        tasks.changes.press = Some((line, side));
        true
    }

    fn drag_code(&mut self, row: u16) {
        let height = self.pane.get().1;
        // Past the pane's top or bottom edge the view scrolls along.
        if row == 0 {
            self.browser.scroll_by(-1);
        }
        if row > height {
            self.browser.scroll_by(1);
            self.clamp_scroll();
        }
        let line = self.view_line(row.clamp(1, height.max(1)));
        let Some(tasks) = &mut self.tasks else { return };
        let Some((anchor, side)) = tasks.changes.press else { return };
        tasks.changes.selection = Some(Selection { anchor, head: line, side });
    }

    /// Copies what was picked. A press let go without dragging picked
    /// nothing: that was a click.
    fn release_code(&mut self) {
        let width = self.pane.get().0;
        let Some(tasks) = &mut self.tasks else { return };
        tasks.changes.press = None;
        let Some(selection) = tasks.changes.selection else { return };
        let code = tasks.changes.code_of(width, selection.lines(), selection.side);
        if code.is_empty() {
            return;
        }
        self.notice = match copy_to_clipboard(&code.join("\n")) {
            true => tf("✓ {count} líneas copiadas", &[("count", &code.len())]),
            false => String::new(),
        };
    }
}
