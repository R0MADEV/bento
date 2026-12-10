//! The changed files' scrollbars, as a page's overflow bars: one down the
//! pane's right border and one along its bottom. A press on either jumps
//! there and a drag carries it. Apart from `panels.rs` to keep it in budget.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::Panel;
use crate::tui::browse::{bar_offset, Reach};

/// The bar being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bar {
    Down,
    Across,
}

impl Panel {
    /// How far the changed files scroll down and across, as last drawn.
    pub(super) fn reaches(&self) -> (Option<Reach>, Option<Reach>) {
        // No bars over the folder picker, which keeps its choice in sight.
        let (width, height) = self.pane.get();
        // Jira's board scrolls its own lanes.
        if self.jira_board_shown() {
            return (None, None);
        }
        // Docker's logs and a note: down only, as their long lines wrap.
        if self.tasks.is_none() && !self.help {
            let max = usize::from(self.detail_end());
            return (Some(Reach { max, at: usize::from(self.browser.scroll).min(max), shown: usize::from(height) }), None);
        }
        let Some(tasks) = self.tasks.as_ref().filter(|_| !self.help) else { return (None, None) };
        let is_looking = tasks.search.as_ref().is_some_and(|search| search.look.is_some());
        let is_busy = tasks.adding.is_some() || is_looking;
        if is_busy {
            return (None, None);
        }
        let down_max = tasks.changes.len(width).saturating_sub(usize::from(height));
        let across_max = tasks.changes.pan_max(width);
        let down = Reach { max: down_max, at: usize::from(self.browser.scroll).min(down_max), shown: usize::from(height) };
        let across = Reach { max: across_max, at: tasks.changes.left.min(across_max), shown: tasks.changes.code_room(width) };
        (Some(down), Some(across))
    }

    /// A press on a bar jumps there and dragging moves it. True when the
    /// event was the bars'.
    pub(super) fn drag_bars(&mut self, mouse: MouseEvent, sidebar_width: u16) -> bool {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.dragging_bar = self.bar_at(mouse, sidebar_width),
            MouseEventKind::Drag(MouseButton::Left) if self.dragging_bar.is_some() => {}
            MouseEventKind::Up(MouseButton::Left) if self.dragging_bar.is_some() => {
                self.dragging_bar = None;
                return true;
            }
            _ => return false,
        }
        let Some(bar) = self.dragging_bar else { return false };
        let (width, height) = self.pane.get();
        let (down, across) = self.reaches();
        let max = |reach: Option<Reach>| reach.map_or(0, |reach| reach.max);
        match bar {
            Bar::Down => {
                let line = bar_offset(mouse.row.saturating_sub(1), height, max(down));
                self.browser.scroll = u16::try_from(line).unwrap_or(u16::MAX);
            }
            Bar::Across => {
                let Some(tasks) = &mut self.tasks else { return false };
                tasks.changes.left = bar_offset(mouse.column.saturating_sub(sidebar_width + 1), width, max(across));
            }
        }
        true
    }

    /// The bar under a press, if one is showing there. The pane runs from the
    /// rail's edge, `width` wide inside its borders and `height` tall.
    fn bar_at(&self, mouse: MouseEvent, sidebar_width: u16) -> Option<Bar> {
        let (width, height) = self.pane.get();
        let (down, across) = self.reaches();
        let shows = |reach: Option<Reach>| reach.is_some_and(|reach| reach.max > 0);
        let right = sidebar_width + width + 1;
        let is_on_right = mouse.column == right && (1..=height).contains(&mouse.row);
        let is_on_bottom = mouse.row == height + 1 && mouse.column > sidebar_width && mouse.column < right;
        if is_on_right && shows(down) {
            return Some(Bar::Down);
        }
        if is_on_bottom && shows(across) {
            return Some(Bar::Across);
        }
        None
    }
}
