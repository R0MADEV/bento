//! The right-hand drawer: the panel's third column.
//!
//! The rail says what you can pick and the pane shows what you picked; this
//! holds the conversation about it — a review's report, an agent's answer.
//! It folds like the rail, because it is worth the width only while you are
//! reading it.

pub(super) mod markdown;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, ListState, Paragraph, Wrap};
use crate::i18n::t;

/// A scroll that means "the end": the drawer follows what is added under it,
/// as a chat does, until it is scrolled up.
pub(crate) const FOLLOW: u16 = u16::MAX;

/// Default width: wide enough for a report's prose without starving the pane
/// it sits next to.
pub(crate) const DEFAULT_WIDTH: u16 = 60;
/// Folded still leaves a stub, so there is something to click to get it back.
pub(crate) const COLLAPSED_WIDTH: u16 = 3;
const MIN_WIDTH: u16 = 20;
const MAX_WIDTH_PERCENT: u16 = 70;

const DIM: Style = Style::new().fg(Color::DarkGray);
const FOCUSED: Style = Style::new().fg(Color::Indexed(4));

pub(crate) struct Drawer<'a> {
    pub(crate) title: &'a str,
    pub(crate) hint: &'a str,
    pub(crate) body: &'a str,
    /// Lines scrolled past, so a long report can be read to the end.
    pub(crate) scroll: u16,
    pub(crate) focused: bool,
    /// The box to ask about what is shown, at the drawer's foot like a chat's.
    pub(crate) ask: Option<Ask<'a>>,
}

/// What is being asked, and whether the keys are going into it.
pub(crate) struct Ask<'a> {
    pub(crate) text: &'a str,
    pub(crate) typing: bool,
}

/// Where the ask box sits inside a drawer drawn at `area`: over the hint.
pub(crate) fn ask_area(area: Rect) -> Rect {
    let [_, ask, _] = rows(chrome("", false, false).inner(area), true);
    ask
}

/// The body, the ask box (none without one) and the hint, inside the border.
fn rows(inner: Rect, asks: bool) -> [Rect; 3] {
    let ask = if asks { ASK_HEIGHT } else { 0 };
    Layout::vertical([Constraint::Min(0), Constraint::Length(ask), Constraint::Length(1)]).areas(inner)
}

/// The ask box's height: its text between two borders.
const ASK_HEIGHT: u16 = 3;

impl Ask<'_> {
    fn render(&self, frame: &mut ratatui::Frame, area: Rect) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if self.typing { FOCUSED } else { DIM });
        if !self.typing {
            let placeholder = Line::from(Span::styled(t("Pregunta sobre la review… (a)"), DIM));
            frame.render_widget(Paragraph::new(placeholder).block(block), area);
            return;
        }
        // The end of it, where the cursor is: a long question would push it
        // past the box's edge.
        let room = usize::from(area.width.saturating_sub(3));
        let count = self.text.chars().count();
        let shown: String = self.text.chars().skip(count.saturating_sub(room)).collect();
        let x = area.x + 1 + shown.chars().count() as u16;
        frame.render_widget(Paragraph::new(shown).block(block), area);
        frame.set_cursor_position((x, area.y + 1));
    }
}

/// The drawer's frame: chevron on its left edge, title next to it. Shared with
/// the history, which is the same column showing a different thing — drawn
/// with the rail's component instead, its chevron came out on the far right,
/// pointing the wrong way and nowhere near where the click is tested for.
fn chrome(title: &str, focused: bool, collapsed: bool) -> Block<'static> {
    // Folded, the chevron points back the way it opens; open, it points at
    // the edge it will fold into. Mirrored from the rail's, which folds
    // the other way.
    let chevron = if collapsed { "‹" } else { "›" };
    let heading = match collapsed {
        true => Line::from(Span::styled(chevron, DIM)),
        false => Line::from(vec![
            Span::styled(chevron, DIM),
            Span::raw(" "),
            Span::styled(title.to_string(), Style::new().add_modifier(Modifier::BOLD)),
        ]),
    };
    Block::default()
        .title(heading)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if focused { FOCUSED } else { DIM })
}

impl Drawer<'_> {
    /// Draws it and answers how far its body can be scrolled: the end is
    /// only known at the width it is wrapped to.
    pub(crate) fn render(&self, frame: &mut ratatui::Frame, area: Rect) -> u16 {
        let collapsed = area.width <= COLLAPSED_WIDTH;
        let block = chrome(self.title, self.focused, collapsed);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if collapsed {
            return 0;
        }
        let [body, ask, hint] = rows(inner, self.ask.is_some());
        let text = Paragraph::new(markdown::lines(self.body)).wrap(Wrap { trim: false });
        let past_the_box = text.line_count(body.width).saturating_sub(usize::from(body.height));
        let max = u16::try_from(past_the_box).unwrap_or(FOLLOW - 1);
        frame.render_widget(text.scroll((self.scroll.min(max), 0)), body);
        if let Some(asking) = &self.ask {
            asking.render(frame, ask);
        }
        if !self.hint.is_empty() {
            frame.render_widget(Paragraph::new(Line::from(Span::styled(self.hint, DIM))), hint);
        }
        max
    }
}

/// The list of saved reviews, in the drawer, because that is where the report
/// it opens will land.
pub(crate) struct History<'a> {
    /// One preformatted line per saved review, newest first.
    pub(crate) rows: &'a [String],
    pub(crate) selected: usize,
    pub(crate) focused: bool,
    pub(crate) empty_message: &'a str,
}

impl History<'_> {
    pub(crate) fn render(&self, frame: &mut ratatui::Frame, area: Rect) {
        let collapsed = area.width <= COLLAPSED_WIDTH;
        let block = chrome("REVIEWS", self.focused, collapsed);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if collapsed {
            return;
        }
        if self.rows.is_empty() {
            frame.render_widget(Paragraph::new(Line::from(Span::styled(self.empty_message, DIM))), inner);
            return;
        }
        let rows = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(inner);
        let items: Vec<ListItem> = self.rows.iter().map(|row| ListItem::new(row.clone())).collect();
        let mut state = ListState::default().with_selected(Some(self.selected));
        frame.render_stateful_widget(
            List::new(items).highlight_style(Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD)),
            rows[0],
            &mut state,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(t("↑/↓ · Enter abrir · d borrar · h volver"), DIM))),
            rows[1],
        );
    }
}

/// Which saved review a click landed on, counting from the first row under the
/// border. `None` past the last one: a click on empty space picks nothing
/// rather than the row that happens to be last.
pub(crate) fn history_row_at(row: u16, rows: usize) -> Option<usize> {
    let index = usize::from(row.checked_sub(1)?);
    (index < rows).then_some(index)
}

/// Whether a click grabbed the drawer's left edge, with a column of slack on
/// each side — the divider is one cell and hitting it exactly is fussy.
pub(crate) fn grabs_divider(column: u16, drawer_left: u16) -> bool {
    column + 1 >= drawer_left && column <= drawer_left + 1
}

/// Whether a click landed on the chevron, which folds and unfolds.
pub(crate) fn grabs_chevron(column: u16, row: u16, drawer_left: u16) -> bool {
    row == 0 && column >= drawer_left && column <= drawer_left + 1
}

/// The drawer's width after dragging its edge to `column`, clamped so it can
/// neither vanish nor take over the window.
pub(crate) fn width_after_drag(column: u16, total_width: u16) -> u16 {
    let max = (total_width * MAX_WIDTH_PERCENT / 100).max(MIN_WIDTH);
    total_width.saturating_sub(column).clamp(MIN_WIDTH, max)
}

/// Folds the drawer away, or unfolds it to the width it had before.
pub(crate) fn toggle(current: u16, restored: &mut u16) -> u16 {
    if current > COLLAPSED_WIDTH {
        *restored = current;
        return COLLAPSED_WIDTH;
    }
    *restored
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render(drawer: &Drawer, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| { drawer.render(frame, frame.area()); }).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    fn drawer<'a>(body: &'a str, scroll: u16) -> Drawer<'a> {
        Drawer { title: "REVIEW", hint: "Esc cerrar", body, scroll, focused: false, ask: None }
    }

    /// What `render` answers: how far the body can be scrolled.
    fn max_scroll(drawer: &Drawer, width: u16, height: u16) -> u16 {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut max = 0;
        terminal.draw(|frame| max = drawer.render(frame, frame.area())).unwrap();
        max
    }

    #[test]
    fn it_cannot_be_scrolled_past_its_end_and_follow_shows_the_end() {
        // It scrolled on past the last line into blank rows, with no end.
        let body: String = (1..=20).map(|n| format!("línea {n}\n")).collect();
        // 12 rows: two borders and the hint leave nine for the body.
        assert_eq!(max_scroll(&drawer(&body, 0), 40, 12), 11);
        let end = render(&drawer(&body, FOLLOW), 40, 12);
        assert!(end[9].contains("línea 20"), "the last line, at the bottom: {end:?}");
        assert!(end[1].contains("línea 12"), "{end:?}");
        assert_eq!(max_scroll(&drawer("corto", 0), 40, 12), 0, "a short one does not scroll");
    }

    #[test]
    fn the_ask_box_sits_at_the_foot_inside_the_drawer() {
        let asking = Drawer { ask: Some(Ask { text: "", typing: false }), ..drawer("veredicto: fail", 0) };
        let screen = render(&asking, 40, 12);
        assert!(screen[1].contains("veredicto: fail"), "the report above it: {screen:?}");
        let placeholder = screen.iter().position(|line| line.contains("Pregunta sobre la review")).expect("its placeholder");
        assert_eq!(placeholder, 12 - 4, "over the hint and the drawer's border: {screen:?}");
        assert!(screen[12 - 2].contains("Esc cerrar"), "the hint stays under it");
        assert_eq!(ask_area(Rect::new(0, 0, 40, 12)), Rect::new(1, 7, 38, 3), "the box itself, for clicks");
    }

    #[test]
    fn typing_shows_the_tail_of_what_is_typed() {
        let long = "una pregunta muy larga que no cabe entera en la caja del cajón";
        let asking = Drawer { ask: Some(Ask { text: long, typing: true }), ..drawer("informe", 0) };
        let screen = render(&asking, 30, 12);
        assert!(screen[12 - 4].contains("la caja del cajón"), "the end, where the cursor is: {screen:?}");
        assert!(!screen.iter().any(|line| line.contains("Pregunta sobre la review")), "no placeholder over the text");
    }

    #[test]
    fn shows_its_title_and_body() {
        let screen = render(&drawer("veredicto: fail", 0), 40, 10).join("\n");
        assert!(screen.contains("REVIEW"));
        assert!(screen.contains("veredicto: fail"));
    }

    #[test]
    fn scrolling_moves_the_body_so_a_long_report_can_be_finished() {
        let body = (1..=20).map(|n| format!("linea {n}")).collect::<Vec<_>>().join("\n");
        let top = render(&drawer(&body, 0), 40, 6).join("\n");
        let further = render(&drawer(&body, 10), 40, 6).join("\n");

        assert!(top.contains("linea 1 "), "el principio se ve sin scroll");
        // "linea 1" alone would match "linea 11"; the trailing space is what
        // makes this about the first line.
        assert!(!further.contains("linea 1 "), "scroll tiene que dejar atrás el principio");
        assert!(further.contains("linea 11"));
    }

    #[test]
    fn folded_it_keeps_a_stub_rather_than_disappearing() {
        let screen = render(&drawer("un informe largo", 0), COLLAPSED_WIDTH, 10).join("\n");
        assert!(!screen.contains("informe"), "plegado no pinta el contenido a medias");
        assert!(screen.contains('‹'), "y deja el chevron para volver a abrirlo");
    }

    #[test]
    fn its_divider_is_on_its_left_edge() {
        // Mirrored from the rail's, whose divider is on its right.
        assert!(grabs_divider(40, 40));
        assert!(grabs_divider(39, 40));
        assert!(!grabs_divider(20, 40));
    }

    #[test]
    fn dragging_left_makes_it_wider() {
        // The drawer grows towards the middle of the window, so a smaller
        // column means a wider drawer — the opposite of the rail.
        assert!(width_after_drag(40, 100) > width_after_drag(70, 100));
    }

    #[test]
    fn it_can_neither_vanish_nor_take_the_whole_window() {
        assert_eq!(width_after_drag(99, 100), MIN_WIDTH);
        assert_eq!(width_after_drag(0, 100), 70);
    }

    #[test]
    fn on_a_narrow_window_the_minimum_still_wins() {
        // 70% of 20 is 14, under MIN_WIDTH: clamp must not invert its bounds.
        assert_eq!(width_after_drag(1, 20), MIN_WIDTH);
    }

    #[test]
    fn folding_and_unfolding_returns_the_width_it_had() {
        let mut restored = DEFAULT_WIDTH;
        let folded = toggle(80, &mut restored);

        assert_eq!(folded, COLLAPSED_WIDTH);
        assert_eq!(toggle(folded, &mut restored), 80, "vuelve a 80, no al ancho por defecto");
    }

    #[test]
    fn the_chevron_is_clickable_on_the_top_row_only() {
        assert!(grabs_chevron(40, 0, 40));
        assert!(!grabs_chevron(40, 3, 40), "eso ya es el cuerpo");
    }

    #[test]
    fn the_history_wears_the_drawer_chrome_so_its_chevron_is_where_the_click_looks() {
        let rows = vec!["27/08 09:00 · feat/x".to_string()];
        let history = History { rows: &rows, selected: 0, focused: false, empty_message: "Sin reviews." };
        let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
        terminal.draw(|frame| history.render(frame, frame.area())).unwrap();
        let buffer = terminal.backend().buffer().clone();

        // The chevron of a right-hand column points at the edge it folds into,
        // and sits on its left — where `grabs_chevron` tests for it. Rendered
        // with the rail's component it came out mirrored, at the far right.
        assert_eq!(buffer[(1, 0)].symbol(), "›");
        let screen: String = (0..6)
            .map(|y| (0..30).map(|x| buffer[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("REVIEWS"));
        assert!(screen.contains("feat/x"));
    }

    #[test]
    fn an_empty_history_says_so_instead_of_showing_an_empty_box() {
        let history = History { rows: &[], selected: 0, focused: false, empty_message: "Sin reviews." };
        let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
        terminal.draw(|frame| history.render(frame, frame.area())).unwrap();
        let screen: String = (0..6)
            .map(|y| (0..30).map(|x| terminal.backend().buffer()[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(screen.contains("Sin reviews."));
    }

    #[test]
    fn a_click_picks_the_row_it_landed_on() {
        // Row 0 is the border and the title; the list starts under it.
        assert_eq!(history_row_at(1, 3), Some(0));
        assert_eq!(history_row_at(3, 3), Some(2));
    }

    #[test]
    fn a_click_below_the_last_review_picks_none_of_them() {
        assert_eq!(history_row_at(4, 3), None);
        assert_eq!(history_row_at(0, 3), None, "eso es el borde");
        assert_eq!(history_row_at(1, 0), None, "no hay ninguna");
    }
}
