//! The files panel as seen from the mouse: which chip or row a click
//! landed on. The rail and the drawer already handled the mouse; this is what

use ratatui::layout::Rect;

use crossterm::event::{Event, MouseButton, MouseEvent, MouseEventKind};

use super::ReviewState;

/// Where a click landed inside the files panel.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FileClick {
    /// One of the four filters, by its position in the bar.
    Chip(usize),
    /// A list row, counting from the first visible one.
    Row(usize),
}

/// The first line inside the frame is the filter bar; the list
/// starts right below it.
const BAR_ROW: u16 = 1;

pub(super) fn file_click(review: &ReviewState, column: u16, row: u16, area: Rect) -> Option<FileClick> {
    let inside = column > area.x && column < area.x + area.width - 1;
    if !inside || row < BAR_ROW || row + 1 >= area.y + area.height {
        return None;
    }
    if row == BAR_ROW {
        return chip_at(review, column - area.x - 1).map(FileClick::Chip);
    }
    Some(FileClick::Row(usize::from(row - BAR_ROW - 1)))
}

/// Which chip a bar column falls on. The labels carry the count,
/// so their width changes: they're measured as drawn, not with fixed positions.
fn chip_at(review: &ReviewState, column: u16) -> Option<usize> {
    for (index, (start, end)) in super::rows::chip_ranges(review).into_iter().enumerate() {
        let is_inside = column >= start && column < end;
        if is_inside {
            return Some(index);
        }
    }
    None
}

/// The list's height inside the panel: minus the frame's two borders, the
/// filter bar and, with a PR open, its band. Drawing and mouse
/// have to count the same or the click marks the neighbouring row.
pub(in crate::tui) fn list_height(review: &ReviewState, area: Rect) -> usize {
    let strip = u16::from(!review.pr_summary.is_empty());
    usize::from(area.height.saturating_sub(3).saturating_sub(strip))
}

impl ReviewState {
    /// The first visible row, with the marked one at mid-height: reading a
    /// diff what matters is what's around the line you're
    /// on. At the start and end it goes as far as there is, since leaving half
    /// the screen blank to centre it would be worse.
    pub(in crate::tui) fn scroll_offset(&self, selected: usize, height: usize, rows: usize) -> usize {
        let height = height.max(1);
        let last = rows.saturating_sub(height);
        // While you drag, the view stays still: if it recentres, the
        // list moves under the mouse and the block you're pointing at stops
        // being the one you release. It only follows if the cursor leaves.
        if self.drag_anchor.is_some() {
            let current = self.files_offset.get().min(last);
            let visible = selected >= current && selected < current + height;
            if visible {
                return current;
            }
        }
        selected.saturating_sub(height / 2).min(last)
    }
}


impl ReviewState {
    /// The space the files panel takes: between the rail and the report.
    /// The same split `draw_browse` makes, otherwise the click lands in the wrong place.
    pub(in crate::tui) fn files_area(&self, total: u16, height: u16, sidebar_width: u16) -> Rect {
        let drawer = if self.drawer_open { self.drawer_width } else { 0 };
        let width = total.saturating_sub(sidebar_width).saturating_sub(drawer);
        // Minus whatever an open text box takes, or the click would land
        // one row below what you see.
        let height = height.saturating_sub(super::draw::input_height(self));
        Rect::new(sidebar_width, 0, width, height)
    }

    /// The key a click on the PR buttons asks for, if it landed on one. They're
    /// measured as drawn: otherwise a click sends the neighbour's action, and
    /// one of them is approving a PR.
    pub(in crate::tui) fn button_key_at(&self, mouse: MouseEvent, _total: u16, height: u16) -> Option<char> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) || self.current_pr.is_none() {
            return None;
        }
        if mouse.row + 1 != height {
            return None;
        }
        for (start, end, key) in super::rows::button_ranges() {
            let is_inside = mouse.column >= start && mouse.column < end;
            if is_inside {
                return Some(key);
            }
        }
        None
    }

    /// The key a click on the rail options asks for, if it landed on one.
    pub(in crate::tui) fn header_key_at(&self, mouse: MouseEvent, sidebar_width: u16) -> Option<crossterm::event::KeyCode> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) || mouse.column >= sidebar_width {
            return None;
        }
        // The divider overlaps the rail's last column and wins: a drag read
        // as an option would switch agent every time the panel is narrowed.
        // Collapsed, the header isn't drawn, so it doesn't respond either.
        let collapsed = sidebar_width <= crate::tui::sidebar::COLLAPSED_WIDTH;
        if collapsed || crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width) {
            return None;
        }
        // Row 0 and column 0 are the frame's border; the header starts inside.
        let line = usize::from(mouse.row.checked_sub(1)?);
        let column = mouse.column.checked_sub(1)?;
        super::rail_header::key_at(self, line, column, sidebar_width.saturating_sub(2))
    }

    /// The name of the rail's button the pointer rests on, under the head's
    /// buttons or over the foot's; none once it moves off, or clicks.
    pub(in crate::tui) fn hover(&mut self, mouse: MouseEvent, sidebar_width: u16, height: u16) {
        let is_rest = mouse.kind == MouseEventKind::Moved;
        self.hover = self.tip_at(mouse, sidebar_width, height).filter(|_| is_rest);
    }

    /// The tooltip shown, to tell whether a move changed anything on screen.
    pub(in crate::tui) fn hover_tip(&self) -> Option<super::rail_header::Tip> {
        self.hover
    }

    fn tip_at(&self, mouse: MouseEvent, sidebar_width: u16, height: u16) -> Option<super::rail_header::Tip> {
        use super::rail_header::{footer_tip_at, tip_at, Tip, BUTTON_LINES};
        let is_drawn = sidebar_width > crate::tui::sidebar::COLLAPSED_WIDTH;
        let is_on_rail = mouse.column < sidebar_width && !crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width);
        if !(is_drawn && is_on_rail) {
            return None;
        }
        let (column, inner) = (mouse.column.checked_sub(1)?, sidebar_width.saturating_sub(2));
        let head = tip_at(self, usize::from(mouse.row.checked_sub(1)?), column, inner).map(|text| (text, 1 + BUTTON_LINES as u16));
        let foot_top = height.checked_sub(5)?;
        let has_foot = self.sidebar_tab != super::SidebarTab::Projects;
        let foot = || footer_tip_at(usize::from(mouse.row.checked_sub(foot_top)?), column, inner).filter(|_| has_foot).map(|text| (text, foot_top - 1));
        let (text, row) = head.or_else(foot)?;
        Some(Tip { text, column: mouse.column, row })
    }

    /// The key a click on the foot's buttons presses: they sit on the lines
    /// over the count, which is over the rail's bottom border. None picking
    /// a project, when the foot is not drawn.
    pub(in crate::tui) fn footer_key_at(&self, mouse: MouseEvent, sidebar_width: u16, height: u16) -> Option<crossterm::event::KeyCode> {
        let is_click = matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left));
        let is_drawn = self.sidebar_tab != super::SidebarTab::Projects && sidebar_width > crate::tui::sidebar::COLLAPSED_WIDTH;
        let is_on_rail = mouse.column < sidebar_width && !crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width);
        if !(is_click && is_drawn && is_on_rail) {
            return None;
        }
        // The foot's four lines sit over the rail's bottom border.
        let line = usize::from(mouse.row.checked_sub(height.checked_sub(5)?)?);
        super::rail_header::footer_key_at(line, mouse.column.checked_sub(1)?, sidebar_width.saturating_sub(2))
    }

    /// Handles a click in the files panel: says whether it was its own. The filter
    /// that was pressed, or the row that was marked — and if it's a file's,
    /// it also expands or closes its diff.
    pub(in crate::tui) async fn handle_files_mouse(&mut self, mouse: MouseEvent, area: Rect) -> bool {
        // Releasing after a drag opens the block's comment, like GitHub:
        // selecting and then hunting for the key that opens it isn't selecting to
        // comment. With no block, releasing is just releasing.
        if matches!(mouse.kind, MouseEventKind::Up(MouseButton::Left)) {
            let selected = self.comment_range().is_some();
            if selected {
                self.start_inline_comment();
            }
            // Releasing ends the drag in any case: the anchor only lives
            // while you hold the button down.
            self.drag_anchor = None;
            return selected;
        }
        let dragging = matches!(mouse.kind, MouseEventKind::Drag(MouseButton::Left));
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) && !dragging {
            return false;
        }
        let Some(click) = file_click(self, mouse.column, mouse.row, area) else { return false };
        // Dragging only stretches the selection: opening the diff of every
        // file you pass over isn't what you're asking for.
        if dragging {
            let FileClick::Row(row) = click else { return false };
            self.select_row(row);
            return true;
        }
        // The margin `+` is GitHub's button: a click there comments on that
        // line, without dragging anything or marking it first.
        let on_marker = mouse.column <= area.x + 2;
        if let (true, FileClick::Row(row)) = (on_marker, &click) {
            self.select_row(*row);
            self.drag_anchor = None;
            if self.selected_diff_line().is_some() {
                self.start_inline_comment();
                return true;
            }
        }
        // A click marks the row and leaves the anchor in case a drag follows;
        // releasing without dragging removes it.
        self.apply_file_click(click).await;
        self.drag_anchor = Some(self.files_selected);
        true
    }

    /// Moves the cursor to one of the visible rows, without touching the anchor.
    fn select_row(&mut self, row: usize) {
        let index = self.files_offset.get() + row;
        if index < self.pane_rows_len() {
            self.files_selected = index;
        }
    }

    async fn apply_file_click(&mut self, click: FileClick) {
        self.focus = super::Focus::Files;
        match click {
            FileClick::Chip(index) => {
                let Some((filter, _)) = self.filter_counts().get(index).copied() else { return };
                self.file_filter = filter;
                self.files_selected = 0;
                self.drag_anchor = None;
            }
            FileClick::Row(row) => {
                // The list may be scrolled: the top row isn't the
                // first in the listing.
                let rows = self.pane_rows_len();
                let index = self.files_offset.get() + row;
                if index >= rows {
                    return;
                }
                let on_file = matches!(self.pane_rows().get(index), Some(super::visible::PaneRow::File(_)));
                self.files_selected = index;
                // Clicking the file opens its diff and closes it again, like
                // the desktop's expander. Over a diff line,
                // the click only marks it: it's the one that gets the comment.
                if on_file {
                    if let Some(path) = self.selected_path() {
                        self.toggle_file(path);
                    }
                }
            }
        }
    }
}

/// All of the review's mouse handling, with what it shares with the terminal list
/// borrowed instead of copied: the rail is the same component in both
/// tabs and has to collapse and drag the same way.
pub(in crate::tui) struct ReviewMouse<'a> {
    pub(in crate::tui) width: &'a mut u16,
    pub(in crate::tui) restored: &'a mut u16,
    pub(in crate::tui) dragging_rail: &'a mut bool,
    pub(in crate::tui) dragging_drawer: &'a mut bool,
    pub(in crate::tui) total: u16,
    pub(in crate::tui) height: u16,
}

impl ReviewMouse<'_> {
    pub(in crate::tui) async fn handle(mut self, review: &mut ReviewState, mouse: MouseEvent) {
        review.hover(mouse, *self.width, self.height);
        // The wheel doesn't get here: the loop gathers the whole burst before
        // redrawing, otherwise a trackpad gesture is thirty redraws.
        if self.drawer(review, mouse) {
            return;
        }
        // While the rail's edge is held, every move is the rail's: dragged
        // fast, the pointer is over the files before the edge catches up, and
        // they took the move as a code selection.
        if *self.dragging_rail {
            return self.rail(review, mouse);
        }
        if let Some(key) = review.button_key_at(mouse, self.total, self.height) {
            // "Enviar comentario" is the PR's, even while the drawer shows a
            // review, where its key `a` asks the review instead.
            match key {
                'a' => review.start_pr_comment(),
                key => {
                    review.handle_event(Event::Key(crossterm::event::KeyCode::Char(key).into())).await;
                }
            }
            return;
        }
        // The rail options carry their key written out ("Agente: claude (g)"):
        // a click sends that same key, so both paths do the same thing.
        let pressed = review.header_key_at(mouse, *self.width).or_else(|| review.footer_key_at(mouse, *self.width, self.height));
        if let Some(key) = pressed {
            // Touching the rail is looking at the rail: otherwise a `c` pressed there
            // would comment on whatever diff line was left marked in the panel.
            review.focus = super::Focus::Sidebar;
            review.handle_event(Event::Key(key.into())).await;
            return;
        }
        let files = review.files_area(self.total, self.height, *self.width);
        if review.handle_files_mouse(mouse, files).await {
            return;
        }
        self.rail(review, mouse);
    }

    /// The rail: its edge, its chevron and its rows.
    fn rail(self, review: &mut ReviewState, mouse: MouseEvent) {
        let (_, items, _) = super::rail_items::sidebar_rows(review);
        let layout = crate::tui::sidebar::slots(&items, &[]);
        let rail = crate::tui::rail::RailMouse {
            width: self.width,
            restored: self.restored,
            dragging: self.dragging_rail,
            total: self.total,
            height: self.height,
            rows: review.sidebar_len(),
            header_lines: review.header_lines(),
            // Branches take one line each, PRs two: the rows laid out as drawn.
            layout: Some(&layout),
            window: crate::tui::sidebar::painted(),
        };
        match rail.handle(mouse) {
            Some(crate::tui::rail::RailClick::Select(index)) => review.select_sidebar(index),
            Some(crate::tui::rail::RailClick::Action) => review.toggle_run(),
            Some(crate::tui::rail::RailClick::Group(_)) | None => {}
        }
    }

    /// Whether the pointer is on the drawer's ask box.
    fn on_ask_box(&self, review: &ReviewState, mouse: MouseEvent, (left, width): (u16, u16)) -> bool {
        let height = self.height.saturating_sub(super::draw::input_height(review));
        let area = crate::tui::drawer::ask_area(Rect::new(left, 0, width, height));
        area.contains(ratatui::layout::Position::new(mouse.column, mouse.row))
    }

    /// The report's edge and chevron, checked before anything else: they're to
    /// the right of everything that belongs to the rail. Says whether the click was its own.
    fn drawer(&mut self, review: &mut ReviewState, mouse: MouseEvent) -> bool {
        use crate::tui::drawer;

        // The width it really takes: closed it takes none. The configured one
        // used to be checked, so with the drawer closed there was an invisible
        // column that swallowed clicks and dragged a drawer you can't
        // see — and with it, the diff's line selection.
        let width = match review.drawer_open {
            true => review.drawer_width,
            false => 0,
        };
        if width == 0 {
            return false;
        }
        let left = self.total.saturating_sub(width);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if review.asks_review() && self.on_ask_box(review, mouse, (left, width)) => {
                review.start_asking();
                true
            }
            MouseEventKind::Down(MouseButton::Left) if drawer::grabs_chevron(mouse.column, mouse.row, left) => {
                review.toggle_drawer();
                true
            }
            MouseEventKind::Down(MouseButton::Left) if drawer::grabs_divider(mouse.column, left) => {
                *self.dragging_drawer = true;
                true
            }
            MouseEventKind::Drag(MouseButton::Left) if *self.dragging_drawer => {
                review.drawer_width = drawer::width_after_drag(mouse.column, self.total);
                true
            }
            MouseEventKind::Up(MouseButton::Left) if *self.dragging_drawer => {
                *self.dragging_drawer = false;
                true
            }
            // With the history open, its rows are what the column means:
            // reachable with the mouse like any other list in the panel.
            MouseEventKind::Down(MouseButton::Left) if review.showing_history && mouse.column > left => {
                if let Some(index) = drawer::history_row_at(mouse.row, review.checkpoints_len()) {
                    review.select_checkpoint(index);
                }
                true
            }
            _ => false,
        }
    }
}
