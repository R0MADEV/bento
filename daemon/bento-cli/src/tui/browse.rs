//! The shape the Tasks, Docker and Notes tabs share: the rail of things on the
//! left and the selected one's detail on the right, scrolled on its own. The
//! same rail and pane the terminal list uses, so the tabs look like one app.

use crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap};

use super::pane::Pane;
use super::sidebar::{RailGroup, Sidebar, SidebarItem};

/// Rows PgUp/PgDn move the detail.
const PAGE: i32 = 10;
/// The scrollbars' thumbs, drawn over the pane's right and bottom borders.
const DOWN_THUMB: &str = "█";
const ACROSS_THUMB: &str = "▀";
const BAR: Style = Style::new().fg(Color::Indexed(250));

/// How far a pane's content scrolls along one axis: the furthest it can go,
/// where it is, and how much of it shows at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reach {
    pub(super) max: usize,
    pub(super) at: usize,
    pub(super) shown: usize,
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) selected: usize,
    pub(super) scroll: u16,
}

impl Browser {
    /// Arrows and 1-9 pick a row, PgUp/PgDn page the detail. None when the key
    /// is not about moving; otherwise whether the selection changed.
    pub(super) fn key(&mut self, code: KeyCode, rows: usize) -> Option<bool> {
        match code {
            KeyCode::Up => Some(self.select(self.selected.saturating_sub(1), rows)),
            KeyCode::Down => Some(self.select(self.selected + 1, rows)),
            KeyCode::Char(c @ '1'..='9') => Some(self.select(c as usize - '1' as usize, rows)),
            KeyCode::PageUp => { self.scroll_by(-PAGE); Some(false) }
            KeyCode::PageDown => { self.scroll_by(PAGE); Some(false) }
            _ => None,
        }
    }

    /// Picks a row; a new one starts its detail from the top.
    pub(super) fn select(&mut self, index: usize, rows: usize) -> bool {
        let is_another_row = index < rows && index != self.selected;
        if !is_another_row {
            return false;
        }
        self.selected = index;
        self.scroll = 0;
        true
    }

    pub(super) fn scroll_by(&mut self, delta: i32) {
        self.scroll = (i32::from(self.scroll) + delta).clamp(0, i32::from(u16::MAX)) as u16;
    }
}

/// Everything a tab shows, worded by the tab.
pub(super) struct View<'a> {
    pub(super) title: &'a str,
    pub(super) items: &'a [SidebarItem],
    pub(super) empty: &'a str,
    pub(super) pane_title: &'a str,
    pub(super) hint: &'a str,
    pub(super) detail: Vec<Line<'a>>,
    /// The last error, on its own line at the bottom; empty for none.
    pub(super) status: &'a str,
    /// The rail's extras: project headings, a line above the list (a
    /// filter) and lines pinned below it. Empty for a plain rail.
    pub(super) groups: &'a [RailGroup<'a>],
    pub(super) header: &'a [Line<'a>],
    pub(super) footer: &'a [Line<'a>],
    /// Whether long detail lines wrap. Off when each line has to stay one
    /// row, so a click can be traced back to the line under it.
    pub(super) wrap: bool,
    /// The detail has the keyboard.
    pub(super) focused: bool,
    /// Lines of the detail scrolled past; 0 when it comes already cut to
    /// what fits.
    pub(super) scroll: u16,
    /// How far the detail scrolls down and across, for scrollbars along the
    /// pane; None when it is not known.
    pub(super) down: Option<Reach>,
    pub(super) across: Option<Reach>,
}

pub(super) fn draw(frame: &mut ratatui::Frame, area: Rect, sidebar_width: u16, browser: &Browser, view: View) {
    let status_height = u16::from(!view.status.is_empty());
    let [body, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(status_height)]).areas(area);
    if status_height > 0 {
        frame.render_widget(Paragraph::new(Span::styled(view.status, Style::new().fg(Color::Red))), status);
    }
    let [rail, detail] = Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(1)]).areas(body);
    let sidebar = Sidebar { empty_message: view.empty, groups: view.groups, header: view.header, footer: view.footer, ..Sidebar::new(view.title, view.items, browser.selected) };
    sidebar.render(frame, rail);
    let inner = Pane { title: view.pane_title, hint: view.hint, focused: view.focused }.render(frame, detail);
    let text = Paragraph::new(view.detail).scroll((view.scroll, 0));
    let text = if view.wrap { text.wrap(Wrap { trim: false }) } else { text };
    frame.render_widget(text, inner);
    scrollbars(frame, detail, view.down, view.across);
}

/// Thumbs on the right and bottom borders of `pane` saying where the detail
/// is scrolled to. Nothing along an axis where it all fits.
pub(super) fn scrollbars(frame: &mut ratatui::Frame, pane: Rect, down: Option<Reach>, across: Option<Reach>) {
    // Between the frame's corners, which stay the border's.
    let right = Rect { y: pane.y + 1, height: pane.height.saturating_sub(2), ..pane };
    let bottom = Rect { x: pane.x + 1, width: pane.width.saturating_sub(2), ..pane };
    let axes = [(down, ScrollbarOrientation::VerticalRight, DOWN_THUMB, right), (across, ScrollbarOrientation::HorizontalBottom, ACROSS_THUMB, bottom)];
    for (reach, orientation, thumb, track) in axes {
        let Some(reach) = reach.filter(|reach| reach.max > 0) else { continue };
        let mut state = ScrollbarState::new(reach.max + 1).position(reach.at).viewport_content_length(reach.shown);
        let bar = Scrollbar::new(orientation).begin_symbol(None).end_symbol(None).track_symbol(None).thumb_symbol(thumb).thumb_style(BAR);
        frame.render_stateful_widget(bar, track, &mut state);
    }
}

/// Where in `0..=max` a press `pointer` cells along a bar `track` cells long
/// lands: its first cell is the start and its last the end.
pub(super) fn bar_offset(pointer: u16, track: u16, max: usize) -> usize {
    let last = usize::from(track.saturating_sub(1));
    if last == 0 {
        return 0;
    }
    (usize::from(pointer).min(last) * max + last / 2) / last
}

/// Whether a column falls on the detail rather than on the rail.
pub(super) fn on_detail(column: u16, sidebar_width: u16) -> bool {
    column >= sidebar_width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_walk_the_rows_without_leaving_the_list() {
        let mut browser = Browser::default();
        assert_eq!(browser.key(KeyCode::Up, 3), Some(false), "already at the top");
        assert_eq!(browser.key(KeyCode::Down, 3), Some(true));
        assert_eq!(browser.key(KeyCode::Down, 3), Some(true));
        assert_eq!(browser.key(KeyCode::Down, 3), Some(false), "already at the bottom");
        assert_eq!(browser.selected, 2);
    }

    #[test]
    fn a_digit_jumps_to_its_row_if_there_is_one() {
        let mut browser = Browser::default();
        assert_eq!(browser.key(KeyCode::Char('3'), 3), Some(true));
        assert_eq!(browser.selected, 2);
        assert_eq!(browser.key(KeyCode::Char('9'), 3), Some(false));
        assert_eq!(browser.selected, 2);
    }

    #[test]
    fn the_page_keys_scroll_the_detail_but_not_above_its_top() {
        let mut browser = Browser::default();
        assert_eq!(browser.key(KeyCode::PageDown, 3), Some(false));
        assert_eq!(browser.scroll, PAGE as u16);
        browser.key(KeyCode::PageUp, 3);
        browser.key(KeyCode::PageUp, 3);
        assert_eq!(browser.scroll, 0);
    }

    #[test]
    fn another_row_starts_its_detail_from_the_top() {
        let mut browser = Browser { selected: 0, scroll: 30 };
        assert!(browser.select(1, 3));
        assert_eq!(browser.scroll, 0);
        browser.scroll_by(5);
        assert!(!browser.select(1, 3), "same row: nothing changes");
        assert_eq!(browser.scroll, 5);
    }

    #[test]
    fn other_keys_are_not_about_moving() {
        assert_eq!(Browser::default().key(KeyCode::Enter, 3), None);
        assert_eq!(Browser::default().key(KeyCode::Char('x'), 3), None);
    }

    /// The edges of a 10x12 pane with its bars painted: the right one top to
    /// bottom and the bottom one left to right.
    fn edges(down: Option<Reach>, across: Option<Reach>) -> (Vec<String>, Vec<String>) {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(10, 12)).unwrap();
        terminal.draw(|frame| scrollbars(frame, frame.area(), down, across)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        ((0..12).map(|y| buffer[(9, y)].symbol().to_string()).collect(), (0..10).map(|x| buffer[(x, 11)].symbol().to_string()).collect())
    }

    #[test]
    fn a_long_detail_shows_how_far_down_it_is() {
        let (top, _) = edges(Some(Reach { max: 90, at: 0, shown: 10 }), None);
        assert_eq!(top[1], DOWN_THUMB, "{top:?}");
        assert_ne!(top[10], DOWN_THUMB, "{top:?}");
        let (bottom, _) = edges(Some(Reach { max: 90, at: 90, shown: 10 }), None);
        assert_eq!(bottom[10], DOWN_THUMB, "{bottom:?}");
        assert_ne!(bottom[1], DOWN_THUMB, "{bottom:?}");
        assert!(top[0].trim().is_empty() && top[11].trim().is_empty(), "the corners stay the frame's");
    }

    #[test]
    fn a_wide_detail_shows_how_far_across_it_is() {
        let (_, start) = edges(None, Some(Reach { max: 40, at: 0, shown: 8 }));
        assert_eq!(start[1], ACROSS_THUMB, "{start:?}");
        assert_ne!(start[8], ACROSS_THUMB, "{start:?}");
        let (_, end) = edges(None, Some(Reach { max: 40, at: 40, shown: 8 }));
        assert_eq!(end[8], ACROSS_THUMB, "{end:?}");
    }

    #[test]
    fn a_detail_that_fits_has_no_bar() {
        let (right, bottom) = edges(Some(Reach { max: 0, at: 0, shown: 10 }), Some(Reach { max: 0, at: 0, shown: 8 }));
        assert!(right.iter().chain(&bottom).all(|cell| cell.trim().is_empty()));
    }

    #[test]
    fn a_press_along_a_bar_maps_to_as_far_through_the_content() {
        assert_eq!(bar_offset(0, 10, 90), 0);
        assert_eq!(bar_offset(9, 10, 90), 90, "the last cell is the end");
        assert_eq!(bar_offset(30, 10, 90), 90, "past the end is the end");
        assert_eq!(bar_offset(4, 9, 80), 40, "the middle is halfway");
        assert_eq!(bar_offset(3, 1, 80), 0, "a one-cell bar cannot move");
    }

    #[test]
    fn the_detail_starts_where_the_rail_ends() {
        assert!(!on_detail(23, 24));
        assert!(on_detail(24, 24));
    }
}
