//! The bar across the top: one tab per panel, the terminal's take on the
//! desktop app's toolbar. It owns the top rows of the screen; every panel is
//! drawn below it, between blank columns on either side, and sees the mouse as
//! if those rows and columns were not there.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Terminals,
    Tasks,
    Review,
    Docker,
    Notes,
    Jira,
    Rules,
}

/// What an event means once the bar has had its say.
#[derive(Debug, PartialEq)]
pub(super) enum Routed {
    /// A click on a tab.
    Switch(Tab),
    /// For the panel, mouse rows already counted from below the bar.
    Panel(Event),
    /// On the bar but not on a tab.
    Ignored,
}

const TABS: [Tab; 7] = [Tab::Terminals, Tab::Tasks, Tab::Review, Tab::Docker, Tab::Notes, Tab::Jira, Tab::Rules];

/// Rows the bar takes off the top of the screen: its tabs and a blank row
/// under them, so the panels do not sit flush against it.
const HEIGHT: u16 = 2;
/// Blank columns before the first tab and between two of them.
const LEAD: u16 = 1;
const GAP: &str = " │ ";
/// Blank columns kept on either side of the bar and the panels.
const MARGIN: u16 = 2;

const ACTIVE: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const DIM: Style = Style::new().fg(Color::DarkGray);

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Terminals => t("❯_ Terminales"),
            Tab::Tasks => "⎇ Tasks",
            Tab::Review => "◫ Review",
            Tab::Docker => "⬡ Docker",
            Tab::Notes => "▤ Notes",
            Tab::Jira => "◆ Jira",
            Tab::Rules => "§ Rules",
        }
    }

    /// The tab `by` places along the bar, wrapping at either end.
    pub(super) fn step(self, by: i8) -> Tab {
        let count = TABS.len() as i32;
        let index = TABS.iter().position(|tab| *tab == self).unwrap_or(0) as i32;
        TABS[(index + i32::from(by)).rem_euclid(count) as usize]
    }
}

/// Each tab with the columns its label covers, as `draw` lays them out.
fn spans() -> Vec<(Tab, u16, u16)> {
    let gap = Span::raw(GAP).width() as u16;
    let mut spans = Vec::new();
    let mut start = MARGIN + LEAD;
    for tab in TABS {
        let to = start + Span::raw(tab.label()).width() as u16;
        spans.push((tab, start, to));
        start = to + gap;
    }
    spans
}

pub(super) fn tab_at(column: u16) -> Option<Tab> {
    for (tab, from, to) in spans() {
        if (from..to).contains(&column) {
            return Some(tab);
        }
    }
    None
}

/// `width` is the screen's: a mouse over a side margin counts as the panel's
/// nearest column, so a drag let go out there still ends.
pub(super) fn route(event: Event, width: u16) -> Routed {
    let Event::Mouse(mut mouse) = event else { return Routed::Panel(event) };
    if mouse.row >= HEIGHT {
        let last_column = inset(width).saturating_sub(1);
        mouse.row -= HEIGHT;
        mouse.column = mouse.column.saturating_sub(MARGIN).min(last_column);
        return Routed::Panel(Event::Mouse(mouse));
    }
    let is_click = mouse.row == 0 && mouse.kind == MouseEventKind::Down(MouseButton::Left);
    match tab_at(mouse.column) {
        Some(tab) if is_click => Routed::Switch(tab),
        _ => Routed::Ignored,
    }
}

/// Tab walks forward along the bar, Shift+Tab back.
pub(super) fn cycle(key: KeyEvent) -> Option<i8> {
    if key.kind != KeyEventKind::Press {
        return None;
    }
    match key.code {
        KeyCode::Tab => Some(1),
        KeyCode::BackTab => Some(-1),
        _ => None,
    }
}

pub(super) fn draw(frame: &mut ratatui::Frame, area: Rect, active: Tab) {
    let mut line = vec![Span::raw(" ".repeat(usize::from(LEAD)))];
    for (index, tab) in TABS.iter().enumerate() {
        if index > 0 {
            line.push(Span::styled(GAP, DIM));
        }
        let style = if *tab == active { ACTIVE } else { DIM };
        line.push(Span::styled(tab.label(), style));
    }
    let bar = Rect { x: area.x + MARGIN.min(area.width), width: inset(area.width), height: 1.min(area.height), ..area };
    frame.render_widget(Paragraph::new(Line::from(line)), bar);
    draw_ci_notice(frame, area);
}

/// The latest pull request whose CI passed or failed (`ci_notice`), on the
/// blank row under the tabs, at its right end: there it fits however narrow
/// the screen is, cut short when it has to be.
fn draw_ci_notice(frame: &mut ratatui::Frame, area: Rect) {
    let Some((text, turn)) = super::ci_notice::shown() else { return };
    let has_blank_row = area.height >= HEIGHT;
    if !has_blank_row {
        return;
    }
    let row = Rect { x: area.x + MARGIN.min(area.width), y: area.y + 1, width: inset(area.width), height: 1 };
    let color = match turn {
        bento_review::ci_turn::CiTurn::Passed => Color::Green,
        bento_review::ci_turn::CiTurn::Failed => Color::Red,
    };
    let fitted = cut_to(&text, row.width);
    let notice = Paragraph::new(Line::from(Span::styled(fitted, Style::new().fg(color)))).alignment(ratatui::layout::Alignment::Right);
    frame.render_widget(notice, row);
}

/// `text` in at most `width` columns, ending in "…" when it had to be cut.
fn cut_to(text: &str, width: u16) -> String {
    let fits = Span::raw(text).width() as u16 <= width;
    if fits {
        return text.to_string();
    }
    let mut cut = String::new();
    for character in text.chars() {
        let next = format!("{cut}{character}…");
        if Span::raw(next.as_str()).width() as u16 > width {
            break;
        }
        cut.push(character);
    }
    format!("{cut}…")
}

/// A width with both side margins taken off.
fn inset(width: u16) -> u16 {
    width.saturating_sub(2 * MARGIN)
}

/// What is left for the panel under the bar, between the side margins.
pub(super) fn panel_area(area: Rect) -> Rect {
    let height = area.height.saturating_sub(HEIGHT);
    let x = area.x + MARGIN.min(area.width);
    Rect { x, y: area.y + area.height - height, width: inset(area.width), height }
}

/// The screen under the bar, counted from its own top: what the panels lay
/// out and hit-test against, since `route` hands them the mouse that way.
pub(super) fn panel_size(terminal: &ratatui::DefaultTerminal) -> std::io::Result<Rect> {
    let size = terminal.size()?;
    Ok(Rect { x: 0, y: 0, ..panel_area(Rect::new(0, 0, size.width, size.height)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseEvent};

    fn click(column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE })
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// The bar as painted, to find a label's columns the way a user would.
    fn painted(width: u16, active: Tab) -> String {
        let backend = ratatui::backend::TestBackend::new(width, 1);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, frame.area(), active)).unwrap();
        terminal.backend().buffer().content().iter().map(|cell| cell.symbol()).collect()
    }

    fn column_of(bar: &str, label: &str) -> u16 {
        let byte = bar.find(label).expect(label);
        bar[..byte].chars().count() as u16
    }

    #[test]
    fn every_panel_has_its_tab_in_the_desktop_order() {
        let bar = painted(80, Tab::Terminals);
        let order: Vec<usize> = ["Terminales", "Tasks", "Review", "Docker", "Notes"].iter().map(|l| bar.find(l).expect(l)).collect();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{bar}");
    }

    #[test]
    fn a_click_on_a_label_picks_that_tab() {
        let bar = painted(80, Tab::Terminals);
        for (label, tab) in [("Terminales", Tab::Terminals), ("Tasks", Tab::Tasks), ("Review", Tab::Review), ("Docker", Tab::Docker), ("Notes", Tab::Notes)] {
            let column = column_of(&bar, label);
            assert_eq!(tab_at(column), Some(tab), "{label}");
            assert_eq!(route(click(column + 1, 0), 80), Routed::Switch(tab), "{label}");
        }
    }

    #[test]
    fn a_click_past_the_last_tab_is_nobody_s() {
        assert_eq!(tab_at(79), None);
        assert_eq!(route(click(79, 0), 80), Routed::Ignored);
    }

    #[test]
    fn the_panel_sees_the_mouse_from_below_the_bar_and_inside_the_margin() {
        let Routed::Panel(Event::Mouse(mouse)) = route(click(5, 3), 80) else { panic!("for the panel") };
        assert_eq!((mouse.column, mouse.row), (5 - MARGIN, 1));
    }

    #[test]
    fn the_side_margins_count_as_the_panel_s_nearest_edge() {
        let Routed::Panel(Event::Mouse(left)) = route(click(0, 3), 80) else { panic!("for the panel") };
        let Routed::Panel(Event::Mouse(right)) = route(click(79, 3), 80) else { panic!("for the panel") };
        assert_eq!((left.column, right.column), (0, 80 - 2 * MARGIN - 1));
    }

    #[test]
    fn the_blank_row_under_the_bar_is_nobody_s() {
        let bar = painted(80, Tab::Terminals);
        let column = column_of(&bar, "Tasks");
        assert_eq!(route(click(column, 1), 80), Routed::Ignored);
    }

    #[test]
    fn the_bar_leaves_a_margin_before_its_first_tab() {
        let bar = painted(80, Tab::Terminals);
        assert!(column_of(&bar, "❯_") > LEAD, "{bar}");
    }

    #[test]
    fn keys_go_to_the_panel_untouched() {
        let key = Event::Key(press(KeyCode::Char('x')));
        assert_eq!(route(key.clone(), 80), Routed::Panel(key));
    }

    #[test]
    fn tab_and_shift_tab_walk_the_bar_and_wrap_around() {
        assert_eq!(cycle(press(KeyCode::Tab)), Some(1));
        assert_eq!(cycle(press(KeyCode::BackTab)), Some(-1));
        assert_eq!(cycle(press(KeyCode::Enter)), None);
        assert_eq!(Tab::Terminals.step(1), Tab::Tasks);
        assert_eq!(Tab::Notes.step(1), Tab::Jira);
        assert_eq!(Tab::Jira.step(1), Tab::Rules);
        assert_eq!(Tab::Rules.step(1), Tab::Terminals);
        assert_eq!(Tab::Terminals.step(-1), Tab::Rules);
    }

    #[test]
    fn the_panel_gets_everything_under_the_bar() {
        assert_eq!(panel_area(Rect::new(0, 0, 80, 24)), Rect::new(2, 2, 76, 22));
    }

    fn is_bold(active: Tab, label: &str) -> bool {
        let backend = ratatui::backend::TestBackend::new(80, 1);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, frame.area(), active)).unwrap();
        let column = column_of(&painted(80, active), label);
        let cell = &terminal.backend().buffer()[(column, 0)];
        cell.modifier.contains(ratatui::style::Modifier::BOLD)
    }

    #[test]
    fn only_the_active_tab_stands_out() {
        assert!(is_bold(Tab::Docker, "Docker"));
        assert!(!is_bold(Tab::Docker, "Notes"));
    }

    /// Both rows of the bar, as painted.
    fn painted_rows(width: u16) -> Vec<String> {
        let backend = ratatui::backend::TestBackend::new(width, HEIGHT);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, frame.area(), Tab::Terminals)).unwrap();
        let cells: Vec<String> = terminal.backend().buffer().content().iter().map(|cell| cell.symbol().to_string()).collect();
        let mut rows = Vec::new();
        for row in cells.chunks(usize::from(width)) {
            rows.push(row.concat());
        }
        rows
    }

    /// One test for both widths: the notice is global, and two tests would race on it.
    #[test]
    fn the_latest_ci_turn_is_painted_under_the_tabs_cut_to_fit() {
        use bento_review::ci_turn::{CiTurn, CiTurned};
        super::super::ci_notice::heard_now(CiTurned {
            path: "/r/task".into(), number: 402, title: "Rebranding".into(), url: "u".into(), turn: CiTurn::Failed,
        });
        let wide = painted_rows(200);
        assert!(wide[1].trim_end().ends_with("PR #402: el CI ha fallado · Rebranding"), "{wide:?}");
        let narrow = painted_rows(40);
        assert!(narrow[1].trim_end().ends_with("PR #402: el CI ha fallado · Rebrand…"), "{narrow:?}");
        assert!(narrow[0].contains("Terminales"), "{narrow:?}");
    }
}
