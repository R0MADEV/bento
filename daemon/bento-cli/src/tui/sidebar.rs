//! The left rail every panel shares: a titled section, its selectable rows
//! (each a label over a dimmed detail, with a status dot) and an optional
//! action pinned to the bottom. Panels own their data; this owns the look.

use std::cell::Cell;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

/// The dot in front of a row. Panels map their own domain onto these three
/// so the rail reads the same everywhere.
//
// Only Active has a caller today: `terminals.list` reports id/title/cwd and
// no activity, so there is nothing truthful to paint the other two from yet.
// They stay because the rail's vocabulary is the same for every panel, and
// the ones still to come (tasks, review) do distinguish idle from failed.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemStatus {
    Active,
    Idle,
    Error,
}

#[derive(Clone)]
pub(crate) struct SidebarItem {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) status: ItemStatus,
    /// A third line of chips under the detail (a task's ↑↓, PR, changes).
    /// Empty keeps the row two lines tall, as every rail had it.
    pub(crate) badges: Vec<Span<'static>>,
}

impl SidebarItem {
    pub(crate) fn new(label: String, detail: String, status: ItemStatus) -> Self {
        Self { label, detail, status, badges: Vec::new() }
    }

    /// Its name, then its detail and its chips when it has them: a row that
    /// is only a name (a branch) takes one line.
    fn height(&self) -> u16 {
        1 + u16::from(!self.detail.is_empty()) + u16::from(!self.badges.is_empty())
    }
}

/// A heading over a run of the rail's items: a project over its tasks.
pub(crate) struct RailGroup<'a> {
    pub(crate) name: &'a str,
    pub(crate) items: std::ops::Range<usize>,
    pub(crate) folded: bool,
}

/// What a line of the list belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Group(usize),
    Item(usize),
}

/// The list laid out: each slot with its first line (counted from the top of
/// the list) and its height. Painting and clicking both read it, so a click
/// always lands on what is drawn under it.
pub(crate) fn slots(items: &[SidebarItem], groups: &[RailGroup]) -> Vec<(Slot, u16, u16)> {
    let mut layout = Vec::new();
    let mut top = 0;
    let mut place = |slot: Slot, height: u16, top: &mut u16| {
        layout.push((slot, *top, height));
        *top += height;
    };
    if groups.is_empty() {
        for (index, item) in items.iter().enumerate() {
            place(Slot::Item(index), item.height(), &mut top);
        }
        return layout;
    }
    for (index, group) in groups.iter().enumerate() {
        // A blank line between two groups, as the app spaces them.
        top += u16::from(index > 0);
        place(Slot::Group(index), 1, &mut top);
        if group.folded {
            continue;
        }
        for item in group.items.clone().filter(|item| *item < items.len()) {
            place(Slot::Item(item), items[item].height(), &mut top);
        }
    }
    layout
}

/// The stretch of the list a painted rail showed: the lines scrolled past and
/// how many fit. Only one rail is on screen at a time, so the mouse reads back
/// the last one painted and a click lands on the row drawn under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) scroll: u16,
    pub(crate) height: u16,
}

impl Default for Window {
    /// Nothing painted yet: the list as if it all fitted.
    fn default() -> Self {
        Window { scroll: 0, height: u16::MAX }
    }
}

thread_local! {
    static PAINTED: Cell<Window> = Cell::new(Window::default());
}

/// What the last rail painted showed of its list.
pub(crate) fn painted() -> Window {
    PAINTED.with(Cell::get)
}

/// Lines to scroll past so the selected row shows whole in `height` lines,
/// moving as little as possible from where the rail was (`previous`).
pub(crate) fn scroll_for(layout: &[(Slot, u16, u16)], selected: usize, height: u16, previous: u16) -> u16 {
    let end = layout.last().map_or(0, |(_, top, rows)| top + rows);
    let scroll = previous.min(end.saturating_sub(height));
    let Some(&(_, top, rows)) = layout.iter().find(|(slot, _, _)| *slot == Slot::Item(selected)) else { return scroll };
    if top < scroll {
        return top;
    }
    row_start_from(layout, scroll.max((top + rows).saturating_sub(height)))
}

/// The first row's top at or after `line`, so the rail never opens on the
/// second half of a row.
fn row_start_from(layout: &[(Slot, u16, u16)], line: u16) -> u16 {
    layout.iter().map(|(_, top, _)| *top).find(|top| *top >= line).unwrap_or(line)
}

/// The line of the list under `row` of the rail, whose list starts below its
/// top border and `header_lines` of fixed context; None off the list.
fn list_line(row: u16, header_lines: u16, window: Window) -> Option<u16> {
    // Row 0 is the block's border; the header sits directly under it.
    let line = row.checked_sub(1 + header_lines)?;
    (line < window.height).then_some(line + window.scroll)
}

/// The slot under a click at `row` of the rail.
pub(crate) fn slot_at(layout: &[(Slot, u16, u16)], row: u16, header_lines: u16, window: Window) -> Option<Slot> {
    let line = list_line(row, header_lines, window)?;
    layout
        .iter()
        .find(|(_, top, height)| (*top..*top + *height).contains(&line))
        .map(|(slot, _, _)| *slot)
}

pub(crate) struct Sidebar<'a> {
    pub(crate) title: &'a str,
    pub(crate) items: &'a [SidebarItem],
    pub(crate) selected: usize,
    /// Pinned to the bottom, e.g. "+ Nuevo agente". None hides the row.
    pub(crate) action: Option<&'a str>,
    pub(crate) empty_message: &'a str,
    /// Fixed lines above the list — the context a panel needs on screen at
    /// all times (Review's project, base and agent). Empty for a plain rail.
    pub(crate) header: &'a [Line<'a>],
    /// Tints the border when this rail has the keyboard.
    pub(crate) focused: bool,
    /// Headings over runs of items; empty for a flat list.
    pub(crate) groups: &'a [RailGroup<'a>],
    /// Lines pinned to the bottom of the rail, above the action.
    pub(crate) footer: &'a [Line<'a>],
}

impl<'a> Sidebar<'a> {
    /// A rail with nothing but a list, which is what most panels want.
    pub(crate) fn new(title: &'a str, items: &'a [SidebarItem], selected: usize) -> Self {
        Self { title, items, selected, action: None, empty_message: "", header: &[], focused: false, groups: &[], footer: &[] }
    }
}

/// Each row is the label over its detail, so the list advances two rows at a
/// time and the action's height has to be reserved up front.
const ROWS_PER_ITEM: u16 = 2;
const ACTION_HEIGHT: u16 = 3;

const DIM: Style = Style::new().fg(Color::DarkGray);
const SELECTED: Style = Style::new().bg(Color::Indexed(236));
/// Matches the pane's focused border, so both halves agree on what focus
/// looks like.
const FOCUSED: Style = Style::new().fg(Color::Indexed(4));

impl ItemStatus {
    fn dot(self) -> Span<'static> {
        let color = match self {
            ItemStatus::Active => Color::Green,
            ItemStatus::Idle => Color::DarkGray,
            ItemStatus::Error => Color::Red,
        };
        Span::styled("●", Style::new().fg(color))
    }
}

impl Sidebar<'_> {
    pub(crate) fn render(&self, frame: &mut ratatui::Frame, area: Rect) {
        // No room for the action's own box once collapsed, and half a button
        // reads as a glitch.
        let action_height = if self.action.is_some() && area.width > COLLAPSED_WIDTH { ACTION_HEIGHT } else { 0 };
        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(action_height)]).split(area);

        let collapsed = area.width <= COLLAPSED_WIDTH;
        // Collapsed, the chevron points the way back out; expanded, it points
        // at the edge it will fold into.
        let chevron = if collapsed { "›" } else { "‹" };
        let block = Block::default()
            .title(Line::from(Span::styled(
                if collapsed { "" } else { self.title },
                Style::new().add_modifier(Modifier::BOLD),
            )))
            .title_top(Line::from(Span::styled(chevron, DIM)).right_aligned())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if self.focused { FOCUSED } else { DIM });
        let inner = block.inner(rows[0]);
        frame.render_widget(block, rows[0]);
        if collapsed {
            return;
        }
        // The header is fixed context, so it takes its rows off the top and
        // the list gets what is left.
        let split = Layout::vertical([
            Constraint::Length(self.header.len() as u16),
            Constraint::Min(0),
            Constraint::Length(self.footer.len() as u16),
        ])
        .split(inner);
        if !self.header.is_empty() {
            frame.render_widget(Paragraph::new(self.header.to_vec()), split[0]);
        }
        self.render_items(frame, split[1]);
        if !self.footer.is_empty() {
            frame.render_widget(Paragraph::new(self.footer.to_vec()), split[2]);
        }

        if let Some(action) = self.action {
            let button = Paragraph::new(Line::from(Span::styled(action, DIM))).block(
                Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(DIM),
            );
            frame.render_widget(button, rows[1]);
        }
    }

    fn render_items(&self, frame: &mut ratatui::Frame, area: Rect) {
        if self.items.is_empty() {
            frame.render_widget(Paragraph::new(Line::from(Span::styled(self.empty_message, DIM))), area);
            return;
        }
        // Painted row by row rather than as a List: a row is two or three
        // lines tall and the selection has to tint all of them, which a
        // ListItem highlight cannot do without also tinting the gap between rows.
        let layout = slots(self.items, self.groups);
        let scroll = scroll_for(&layout, self.selected, area.height, painted().scroll);
        PAINTED.with(|painted| painted.set(Window { scroll, height: area.height }));
        // How far down the list is, on the rail's right border.
        let end = layout.last().map_or(0, |(_, top, rows)| top + rows);
        let reach = crate::tui::browse::Reach { max: usize::from(end.saturating_sub(area.height)), at: usize::from(scroll), shown: usize::from(area.height) };
        let border = Rect { x: area.x, y: area.y.saturating_sub(1), width: area.width + 1, height: area.height + 2 };
        crate::tui::browse::scrollbars(frame, border, Some(reach), None);
        for (slot, top, height) in layout {
            if top < scroll {
                continue;
            }
            let y = area.y + top - scroll;
            if y + height > area.y + area.height {
                break;
            }
            let row = Rect { x: area.x, y, width: area.width, height };
            match slot {
                Slot::Group(index) => self.render_group(frame, row, index),
                Slot::Item(index) => self.render_item(frame, row, index),
            }
        }
    }

    fn render_group(&self, frame: &mut ratatui::Frame, row: Rect, index: usize) {
        let Some(group) = self.groups.get(index) else { return };
        let chevron = if group.folded { "▸" } else { "▾" };
        let name = format!("{chevron} {}", group.name.to_uppercase());
        let count = group.items.len().to_string();
        let room = usize::from(row.width).saturating_sub(name.chars().count() + count.chars().count() + 1);
        let line = Line::from(vec![
            Span::styled(name, DIM.add_modifier(Modifier::BOLD)),
            Span::raw(" ".repeat(room)),
            Span::styled(count, DIM),
        ]);
        frame.render_widget(Paragraph::new(line), row);
    }

    fn render_item(&self, frame: &mut ratatui::Frame, row: Rect, index: usize) {
        let Some(item) = self.items.get(index) else { return };
        let style = if index == self.selected { SELECTED } else { Style::default() };
        let mut lines = vec![Line::from(vec![item.status.dot(), Span::raw(" "), Span::raw(item.label.as_str())])];
        if !item.detail.is_empty() {
            lines.push(Line::from(vec![Span::raw("  "), Span::styled(item.detail.as_str(), DIM)]));
        }
        if !item.badges.is_empty() {
            lines.push(Line::from([vec![Span::raw("  ")], item.badges.clone()].concat()));
        }
        frame.render_widget(Paragraph::new(lines).style(style), row);
    }
}

/// Default width: fits "+ Nuevo agente" plus the rail's borders.
pub(crate) const DEFAULT_WIDTH: u16 = 24;
/// Collapsed still leaves a stub: a rail that vanishes entirely gives the user
/// nothing to click to bring it back.
pub(crate) const COLLAPSED_WIDTH: u16 = 3;
/// Narrower than this and the labels stop being readable; wider and the rail
/// starts eating the panel it is meant to serve.
const MIN_WIDTH: u16 = 14;
const MAX_WIDTH_PERCENT: u16 = 50;

/// Whether a click at `column` grabbed the rail's right edge. One column of
/// slack on each side: the divider is a single cell and hitting it exactly
/// with a mouse is needlessly fussy.
pub(crate) fn grabs_divider(column: u16, width: u16) -> bool {
    let divider = width.saturating_sub(1);
    column + 1 >= divider && column <= divider + 1
}

/// Whether a click landed on the action pinned to the rail's bottom. It is
/// not painted on a collapsed rail, so it must not answer there either.
pub(crate) fn grabs_action(column: u16, row: u16, width: u16, height: u16) -> bool {
    // Below this the list's own Min(1) wins the layout and the button is
    // squeezed out, so there is nothing there to click.
    if column >= width || width <= COLLAPSED_WIDTH || height <= ACTION_HEIGHT {
        return false;
    }
    row >= height - ACTION_HEIGHT && row < height
}

/// Which row a click at (`column`, `row`) landed on, if any. Rows are two
/// lines tall and start below the block's top border and the `header_lines`
/// of fixed context above them, so this has to mirror what `render` paints —
/// a click that selects a different row than the one under the pointer is
/// worse than no click at all.
pub(crate) fn item_at_with_header(
    column: u16,
    row: u16,
    width: u16,
    count: usize,
    header_lines: u16,
    window: Window,
) -> Option<usize> {
    if column >= width || width <= COLLAPSED_WIDTH {
        return None;
    }
    let index = (list_line(row, header_lines, window)? / ROWS_PER_ITEM) as usize;
    (index < count).then_some(index)
}

/// The rail's width after dragging its divider to `column`, clamped so it can
/// neither vanish nor take over the screen.
pub(crate) fn width_after_drag(column: u16, total_width: u16) -> u16 {
    let max = (total_width * MAX_WIDTH_PERCENT / 100).max(MIN_WIDTH);
    (column + 1).clamp(MIN_WIDTH, max)
}

/// El ancho del raíl tras mover `delta` columnas con el teclado, dentro de los
/// mismos límites que respeta el ratón. Con teclado se puede pedir cualquier
/// cosa —mantener pulsada una flecha— así que los topes son parte de la regla,
/// no del gesto.
pub(crate) fn width_after_nudge(current: u16, delta: i16, total_width: u16) -> u16 {
    let max = (total_width * MAX_WIDTH_PERCENT / 100).max(MIN_WIDTH);
    let moved = i32::from(current) + i32::from(delta);
    moved.clamp(i32::from(MIN_WIDTH), i32::from(max)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn item(label: &str, detail: &str, status: ItemStatus) -> SidebarItem {
        SidebarItem::new(label.into(), detail.into(), status)
    }

    fn task(label: &str) -> SidebarItem {
        SidebarItem { badges: vec![Span::raw("limpio")], ..item(label, "irontec/deitu", ItemStatus::Idle) }
    }

    #[test]
    fn a_plain_rail_keeps_its_two_line_rows() {
        let items = [item("a", "~", ItemStatus::Idle), item("b", "~", ItemStatus::Idle)];
        assert_eq!(slots(&items, &[]), [(Slot::Item(0), 0, 2), (Slot::Item(1), 2, 2)]);
    }

    #[test]
    fn groups_head_their_items_with_a_gap_between_groups() {
        let items = [task("a"), task("b"), task("c")];
        let groups = [
            RailGroup { name: "DEITU", items: 0..2, folded: false },
            RailGroup { name: "IVOZ", items: 2..3, folded: false },
        ];
        assert_eq!(slots(&items, &groups), [
            (Slot::Group(0), 0, 1),
            (Slot::Item(0), 1, 3),
            (Slot::Item(1), 4, 3),
            (Slot::Group(1), 8, 1),
            (Slot::Item(2), 9, 3),
        ]);
    }

    #[test]
    fn a_folded_group_hides_its_items() {
        let items = [task("a"), task("b")];
        let groups = [
            RailGroup { name: "DEITU", items: 0..1, folded: true },
            RailGroup { name: "IVOZ", items: 1..2, folded: false },
        ];
        assert_eq!(slots(&items, &groups), [(Slot::Group(0), 0, 1), (Slot::Group(1), 2, 1), (Slot::Item(1), 3, 3)]);
    }

    #[test]
    fn a_click_finds_its_slot_below_the_border_and_header() {
        let layout = [(Slot::Group(0), 0, 1), (Slot::Item(0), 1, 3), (Slot::Group(1), 5, 1)];
        // Border on row 0, one header line on row 1: the list starts on row 2.
        assert_eq!(slot_at(&layout, 1, 1, Window::default()), None, "the header");
        assert_eq!(slot_at(&layout, 2, 1, Window::default()), Some(Slot::Group(0)));
        assert_eq!(slot_at(&layout, 5, 1, Window::default()), Some(Slot::Item(0)), "the chips are its row too");
        assert_eq!(slot_at(&layout, 6, 1, Window::default()), None, "the gap between groups");
        assert_eq!(slot_at(&layout, 7, 1, Window::default()), Some(Slot::Group(1)));
        assert_eq!(slot_at(&layout, 30, 1, Window::default()), None);
    }

    #[test]
    fn a_grouped_rail_paints_headings_with_counts_and_the_chips() {
        let items = [task("DEITU-1636"), task("DEITU-1621")];
        let groups = [RailGroup { name: "deitu", items: 0..2, folded: false }];
        let sidebar = Sidebar { groups: &groups, ..Sidebar::new("TAREAS", &items, 0) };
        let screen = render(&sidebar, 30, 12);
        let heading = screen.iter().find(|line| line.contains("DEITU ")).expect("heading");
        assert!(heading.contains('▾') && heading.contains('2'), "{heading}");
        let row = screen.iter().position(|line| line.contains("DEITU-1636")).expect("row");
        assert!(screen[row + 1].contains("irontec/deitu"));
        assert!(screen[row + 2].contains("limpio"));
    }

    #[test]
    fn a_row_with_nothing_under_its_name_takes_one_line() {
        // A branch is only its name: two lines each left half the rail blank.
        let items = [item("PROVIDER-2300", "", ItemStatus::Idle), item("PROVIDER-2317", "", ItemStatus::Idle), item("deitu", "irontec/deitu", ItemStatus::Idle)];
        let layout = slots(&items, &[]);
        assert_eq!(layout, vec![(Slot::Item(0), 0, 1), (Slot::Item(1), 1, 1), (Slot::Item(2), 2, 2)]);
        let screen = render(&Sidebar::new("RAMAS", &items, 0), 28, 8);
        assert!(screen[1].contains("PROVIDER-2300") && screen[2].contains("PROVIDER-2317"), "{screen:?}");
        assert!(screen[3].contains("deitu") && screen[4].contains("irontec/deitu"), "{screen:?}");
    }

    #[test]
    fn the_footer_sits_at_the_bottom_of_the_rail() {
        let items = [task("a")];
        let footer = [Line::raw("+ Nueva tarea… (n)"), Line::raw("▸ Añadir proyecto… (a)")];
        let sidebar = Sidebar { footer: &footer, ..Sidebar::new("TAREAS", &items, 0) };
        let screen = render(&sidebar, 28, 12);
        assert!(screen[9].contains("+ Nueva tarea… (n)"), "{screen:?}");
        assert!(screen[10].contains("▸ Añadir proyecto… (a)"), "{screen:?}");
    }

    fn numbered(count: usize) -> Vec<SidebarItem> {
        (0..count).map(|n| item(&format!("row{n:02}"), "~", ItemStatus::Idle)).collect()
    }

    #[test]
    fn a_long_rail_scrolls_to_keep_the_selection_in_sight() {
        let items = numbered(20);
        let screen = render(&Sidebar::new("DOCKER", &items, 19), 20, 10).join("\n");
        assert!(screen.contains("row19"), "{screen}");
        assert!(!screen.contains("row00"), "{screen}");
        assert_eq!(painted(), Window { scroll: 40 - 8, height: 8 });
    }

    #[test]
    fn the_rail_moves_only_as_far_as_the_selection_needs() {
        let layout = slots(&numbered(20), &[]);
        assert_eq!(scroll_for(&layout, 3, 8, 0), 0, "already in sight");
        assert_eq!(scroll_for(&layout, 4, 8, 0), 2, "one row past the bottom");
        assert_eq!(scroll_for(&layout, 5, 8, 6), 6, "in sight where it was");
        assert_eq!(scroll_for(&layout, 2, 8, 6), 4, "one row above the top");
        assert_eq!(scroll_for(&layout, 0, 8, 99), 0, "never past the end");
    }

    #[test]
    fn the_rail_never_starts_halfway_through_a_row() {
        let layout = slots(&numbered(20), &[]);
        assert_eq!(scroll_for(&layout, 4, 7, 0), 4, "a whole row off the top, not one line");
        assert_eq!(scroll_for(&layout, 0, 7, 99), 0);
    }

    #[test]
    fn a_click_on_a_scrolled_rail_lands_on_the_row_drawn_there() {
        let window = Window { scroll: 6, height: 8 };
        assert_eq!(item_at_with_header(5, 1, 24, 20, 0, window), Some(3));
        assert_eq!(item_at_with_header(5, 9, 24, 20, 0, window), None, "below the list, on the footer");
        let layout = slots(&numbered(20), &[]);
        assert_eq!(slot_at(&layout, 1, 0, window), Some(Slot::Item(3)));
    }

    /// Renders the rail on its own and returns the screen as text lines, so a
    /// test can assert on what is actually painted.
    fn render(sidebar: &Sidebar, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| sidebar.render(frame, frame.area())).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    #[test]
    fn a_list_taller_than_the_rail_shows_a_bar_on_its_edge_and_a_short_one_none() {
        let edge = |count: usize| {
            let items: Vec<SidebarItem> = (0..count).map(|n| item(&format!("c{n}"), "~", ItemStatus::Active)).collect();
            let screen = render(&Sidebar::new("DOCKER", &items, 0), 24, 12);
            screen.iter().filter(|line| line.ends_with('█')).count()
        };
        assert!(edge(20) > 0, "forty lines in ten");
        assert_eq!(edge(2), 0);
    }

    #[test]
    fn shows_the_section_title() {
        let items = [item("Agent 1", "~", ItemStatus::Active)];
        let sidebar = Sidebar::new("TERMINAL", &items, 0);

        assert!(render(&sidebar, 20, 10).join("\n").contains("TERMINAL"));
    }

    #[test]
    fn shows_each_item_over_its_detail() {
        let items = [item("Agent 1", "~/proyecto", ItemStatus::Active)];
        let sidebar = Sidebar::new("TERMINAL", &items, 0);

        let screen = render(&sidebar, 24, 10);
        let label_row = screen.iter().position(|line| line.contains("Agent 1")).expect("falta el label");
        assert!(screen[label_row + 1].contains("~/proyecto"), "el detalle va justo debajo del label");
    }

    #[test]
    fn marks_the_selected_item_and_only_that_one() {
        let items = [
            item("Agent 1", "~", ItemStatus::Active),
            item("Agent 2", "~", ItemStatus::Idle),
        ];
        let sidebar = Sidebar::new("TERMINAL", &items, 1);

        let mut terminal = Terminal::new(TestBackend::new(24, 10)).unwrap();
        terminal.draw(|frame| sidebar.render(frame, frame.area())).unwrap();
        let buffer = terminal.backend().buffer().clone();

        let row_of = |needle: &str| {
            (0..10u16)
                .find(|y| (0..24u16).map(|x| buffer[(x, *y)].symbol().to_string()).collect::<String>().contains(needle))
                .expect("fila no encontrada")
        };
        let background = |y: u16| buffer[(2u16, y)].style().bg;
        assert_ne!(background(row_of("Agent 2")), background(row_of("Agent 1")));
    }

    #[test]
    fn pins_the_action_to_the_bottom() {
        let items = [item("Agent 1", "~", ItemStatus::Active)];
        let sidebar = Sidebar { action: Some("+ Nuevo agente"), ..Sidebar::new("TERMINAL", &items, 0) };

        let screen = render(&sidebar, 24, 12);
        let action_row = screen.iter().position(|line| line.contains("+ Nuevo agente")).expect("falta la acción");
        let item_row = screen.iter().position(|line| line.contains("Agent 1")).unwrap();
        assert!(action_row > item_row, "la acción va debajo de la lista");
        assert!(action_row >= 12 - 3, "la acción va pegada al fondo, no flotando tras la lista");
    }

    #[test]
    fn falls_back_to_the_empty_message_with_no_items() {
        let sidebar = Sidebar { empty_message: "No hay agentes", ..Sidebar::new("TERMINAL", &[], 0) };

        assert!(render(&sidebar, 24, 10).join("\n").contains("No hay agentes"));
    }

    #[test]
    fn a_selection_past_the_end_does_not_panic() {
        let items = [item("Agent 1", "~", ItemStatus::Active)];
        let sidebar = Sidebar::new("TERMINAL", &items, 9);

        assert!(render(&sidebar, 24, 10).join("\n").contains("Agent 1"));
    }

    #[test]
    fn the_divider_is_grabbable_with_a_column_of_slack_on_each_side() {
        // Width 24 → the border sits on column 23.
        assert!(grabs_divider(23, 24));
        assert!(grabs_divider(22, 24));
        assert!(grabs_divider(24, 24));
    }

    #[test]
    fn a_click_inside_the_rail_or_deep_in_the_panel_does_not_grab_it() {
        assert!(!grabs_divider(5, 24));
        assert!(!grabs_divider(40, 24));
    }

    #[test]
    fn dragging_sets_the_width_to_the_column_the_divider_landed_on() {
        assert_eq!(width_after_drag(29, 100), 30);
    }

    #[test]
    fn the_rail_can_neither_vanish_nor_take_over_the_screen() {
        assert_eq!(width_after_drag(0, 100), MIN_WIDTH);
        assert_eq!(width_after_drag(99, 100), 50);
    }

    #[test]
    fn on_a_narrow_terminal_the_minimum_still_wins_over_the_percentage() {
        // 50% of 20 is 10, below MIN_WIDTH: clamp must not invert its bounds
        // and panic.
        assert_eq!(width_after_drag(18, 20), MIN_WIDTH);
    }

    #[test]
    fn a_click_picks_the_row_it_landed_on() {
        // Rows are two lines tall and start below the block's top border, so
        // row 1-2 is the first item and 3-4 the second.
        assert_eq!(item_at_with_header(5, 1, 24, 3, 0, Window::default()), Some(0));
        assert_eq!(item_at_with_header(5, 2, 24, 3, 0, Window::default()), Some(0), "el detalle también selecciona su fila");
        assert_eq!(item_at_with_header(5, 3, 24, 3, 0, Window::default()), Some(1));
        assert_eq!(item_at_with_header(5, 4, 24, 3, 0, Window::default()), Some(1));
    }

    #[test]
    fn a_header_is_painted_above_the_rows() {
        let items = [item("Agent 1", "~", ItemStatus::Active)];
        let header = [Line::from("Proyecto: bento"), Line::from("Base: main")];
        let sidebar = Sidebar { header: &header, ..Sidebar::new("REVIEW", &items, 0) };

        let screen = render(&sidebar, 30, 12);
        let header_row = screen.iter().position(|l| l.contains("Proyecto: bento")).expect("falta el header");
        let item_row = screen.iter().position(|l| l.contains("Agent 1")).expect("falta la fila");
        assert!(header_row < item_row);
    }

    #[test]
    fn a_click_still_picks_the_right_row_under_a_header() {
        // The header pushes the rows down; if item_at ignored it, every click
        // would select a row above the one being pointed at.
        assert_eq!(item_at_with_header(5, 1, 24, 3, 2, Window::default()), None, "eso es el header");
        assert_eq!(item_at_with_header(5, 3, 24, 3, 2, Window::default()), Some(0));
        assert_eq!(item_at_with_header(5, 5, 24, 3, 2, Window::default()), Some(1));
    }

    #[test]
    fn the_action_button_is_clickable_along_its_whole_box() {
        // It is pinned to the bottom ACTION_HEIGHT rows of a 20-row rail.
        assert!(grabs_action(5, 17, 24, 20));
        assert!(grabs_action(5, 19, 24, 20));
    }

    #[test]
    fn a_click_above_the_action_box_is_not_the_action() {
        assert!(!grabs_action(5, 16, 24, 20));
    }

    #[test]
    fn a_collapsed_rail_has_no_action_to_click() {
        // It is not painted when collapsed, so it must not be clickable
        // either — an invisible button that works is worse than none.
        assert!(!grabs_action(1, 19, COLLAPSED_WIDTH, 20));
    }

    #[test]
    fn a_click_outside_the_rail_is_not_the_action() {
        assert!(!grabs_action(30, 19, 24, 20));
    }

    #[test]
    fn a_rail_shorter_than_its_own_action_box_does_not_underflow() {
        assert!(!grabs_action(5, 0, 24, 2));
    }

    #[test]
    fn a_click_on_the_border_or_past_the_last_row_selects_nothing() {
        assert_eq!(item_at_with_header(5, 0, 24, 3, 0, Window::default()), None, "la fila 0 es el borde");
        assert_eq!(item_at_with_header(5, 9, 24, 3, 0, Window::default()), None, "más allá del último item");
    }

    #[test]
    fn a_click_outside_the_rail_is_not_a_row_click() {
        assert_eq!(item_at_with_header(30, 1, 24, 3, 0, Window::default()), None);
    }

    #[test]
    fn a_collapsed_rail_has_no_rows_to_click() {
        assert_eq!(item_at_with_header(1, 1, COLLAPSED_WIDTH, 3, 0, Window::default()), None);
    }

    #[test]
    fn collapsing_leaves_a_stub_the_user_can_still_click_to_get_back() {
        assert_eq!(COLLAPSED_WIDTH, 3, "colapsado no es lo mismo que desaparecido");
        assert!(grabs_divider(COLLAPSED_WIDTH - 1, COLLAPSED_WIDTH));
    }

    #[test]
    fn a_collapsed_rail_shows_the_title_but_not_the_rows() {
        let items = [item("Agent 1", "~", ItemStatus::Active)];
        let sidebar = Sidebar::new("TERMINAL", &items, 0);

        let screen = render(&sidebar, COLLAPSED_WIDTH, 10).join("\n");
        assert!(!screen.contains("Agent 1"), "no cabe una fila en 3 columnas: no se pinta a medias");
    }

    #[test]
    fn dragging_a_collapsed_rail_open_restores_a_usable_width() {
        // Dragging out from the stub must land on something readable rather
        // than the 3-column stub plus one.
        assert_eq!(width_after_drag(1, 100), MIN_WIDTH);
    }

    #[test]
    fn nudging_the_rail_moves_it_within_the_same_limits_as_dragging() {
        assert_eq!(width_after_nudge(24, 2, 100), 26);
        assert_eq!(width_after_nudge(24, -2, 100), 22);
    }

    #[test]
    fn nudging_stops_at_the_ends_instead_of_running_off() {
        // Con teclado se puede pedir cualquier cosa: dejar la flecha pulsada.
        assert_eq!(width_after_nudge(MIN_WIDTH, -50, 100), MIN_WIDTH);
        assert_eq!(width_after_nudge(24, 500, 100), 100 * MAX_WIDTH_PERCENT / 100);
    }
}
