//! The left rail as seen from the mouse: collapsing, dragging the divider and
//! picking a row. Shared by the terminal list and the review, and it lived in
//! `mod.rs`, which went over its size budget.

use crossterm::event::{MouseButton, MouseEventKind};

use super::sidebar;

/// The rail's mouse behaviour, borrowed rather than owned so both the list
/// and the attached view drive the same one: connected, the rail is still
/// there and must still fold, resize and select.
pub(super) struct RailMouse<'a> {
    pub(super) width: &'a mut u16,
    pub(super) restored: &'a mut u16,
    pub(super) dragging: &'a mut bool,
    pub(super) total: u16,
    pub(super) height: u16,
    pub(super) rows: usize,
    /// Lines of fixed context the rail paints above its rows. Ignoring it made
    /// every click in Review land on the wrong row (or on none).
    pub(super) header_lines: u16,
    /// The list as `sidebar::slots` laid it out, for a rail whose rows are
    /// not all two lines (grouped, with chips). None for a plain list.
    pub(super) layout: Option<&'a [(sidebar::Slot, u16, u16)]>,
    /// What the rail last painted showed of a list longer than it.
    pub(super) window: sidebar::Window,
}

/// What a click on the rail asked for. The action is whatever the panel
/// pinned to the bottom of its rail — a new agent, a review run.
pub(super) enum RailClick {
    Select(usize),
    Action,
    /// A group's heading, which folds and unfolds it.
    Group(usize),
}

impl<'a> RailMouse<'a> {
    /// The rail of a screen under the bar, for a list of `rows` with no header.
    pub(super) fn over(
        terminal: &ratatui::DefaultTerminal,
        (width, restored, dragging): (&'a mut u16, &'a mut u16, &'a mut bool),
        rows: usize,
    ) -> std::io::Result<Self> {
        let area = super::nav::panel_size(terminal)?;
        Ok(RailMouse { width, restored, dragging, total: area.width, height: area.height, rows, header_lines: 0, layout: None, window: sidebar::painted() })
    }

    /// Returns what the click asked for, if anything.
    pub(super) fn handle(self, mouse: crossterm::event::MouseEvent) -> Option<RailClick> {
        let on_chevron = mouse.row == 0 && mouse.column + 2 >= *self.width && mouse.column < *self.width;
        match mouse.kind {
            // The chevron sits on the rail's top-right corner; clicking it
            // folds and unfolds.
            MouseEventKind::Down(MouseButton::Left) if on_chevron => {
                *self.width = toggle_sidebar(*self.width, self.restored);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                // The divider wins over the row underneath it: it overlaps the
                // rail's last column, and a resize misread as a selection
                // would swap terminals on every drag.
                *self.dragging = sidebar::grabs_divider(mouse.column, *self.width);
                if *self.dragging {
                    return None;
                }
                if sidebar::grabs_action(mouse.column, mouse.row, *self.width, self.height) {
                    return Some(RailClick::Action);
                }
                if let Some(layout) = self.layout {
                    let on_rail = mouse.column < *self.width && *self.width > sidebar::COLLAPSED_WIDTH;
                    return match sidebar::slot_at(layout, mouse.row, self.header_lines, self.window).filter(|_| on_rail)? {
                        sidebar::Slot::Item(index) => Some(RailClick::Select(index)),
                        sidebar::Slot::Group(index) => Some(RailClick::Group(index)),
                    };
                }
                return sidebar::item_at_with_header(
                    mouse.column, mouse.row, *self.width, self.rows, self.header_lines, self.window,
                )
                .map(RailClick::Select);
            }
            MouseEventKind::Drag(MouseButton::Left) if *self.dragging => {
                *self.width = sidebar::width_after_drag(mouse.column, self.total);
            }
            MouseEventKind::Up(MouseButton::Left) => *self.dragging = false,
            _ => {}
        }
        None
    }
}

/// Pasted text as one line for a single-line box: a newline there would be
/// an Enter, sending half of it.
pub(super) fn pasted_line(text: &str) -> String {
    let mut line = String::new();
    for c in text.replace("\r\n", "\n").chars() {
        let is_break = matches!(c, '\n' | '\r' | '\t');
        if is_break {
            line.push(' ');
            continue;
        }
        if c.is_control() {
            continue;
        }
        line.push(c);
    }
    line
}

/// Whether a key asks to quit the app. Ctrl+C always, because in raw
/// mode it sends no signal and without this there's no way out of the review
/// panel; `q` only when you're not typing, since otherwise a q is a q.
pub(super) fn quits(key: crossterm::event::KeyEvent, typing: bool) -> bool {
    use crossterm::event::{KeyCode, KeyModifiers};

    let is_ctrl_c = key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
    is_ctrl_c || (!typing && key.code == KeyCode::Char('q'))
}

/// The wheel, keeping count of what hasn't yet amounted to a row. A trackpad
/// gesture sends dozens of events and at one row per event a brush scrolls half
/// the screen; this way it takes several to move one, and the remainder waits
/// for the next. It's the same in all three panels on purpose: the wheel has to
/// feel the same whatever you're looking at.
#[derive(Default)]
pub(super) struct Wheel {
    pending: i16,
}

impl Wheel {
    /// How many rows what arrived from the wheel asks to move: a single
    /// event or a gesture's whole burst, already summed.
    pub(super) fn add(&mut self, direction: i16) -> Option<i16> {
        /// Events per row. At one, a trackpad gesture scrolls half the
        /// screen; at four it falls short and you have to insist. This is the
        /// number to tweak if scrolling doesn't feel right.
        const PER_ROW: i16 = 3;

        // Changing direction starts from zero: what was saved going down,
        // subtracted going up, would leave the first brush with no effect.
        if self.pending.signum() != direction.signum() {
            self.pending = 0;
        }
        self.pending += direction;
        if self.pending.abs() < PER_ROW {
            return None;
        }
        let rows = self.pending / PER_ROW;
        self.pending -= rows * PER_ROW;
        Some(rows)
    }
}

/// Lines of code or terminal a wheel event scrolls, as a browser does a notch.
pub(super) const LINES_PER_EVENT: i16 = 3;

/// Whether a mouse event is from the wheel. The count of how much to move is
/// kept by `rail::Wheel`, which lives as long as the session.
pub(super) fn is_wheel(mouse: crossterm::event::MouseEvent) -> bool {
    matches!(mouse.kind, crossterm::event::MouseEventKind::ScrollUp | crossterm::event::MouseEventKind::ScrollDown)
}

/// Whether an event is the pointer moving with no button down. The terminal
/// reports every cell it crosses, and drawing the whole panel again for each
/// competed with the program's output and the keys.
pub(super) fn is_bare_move(event: &crossterm::event::Event) -> bool {
    matches!(event, crossterm::event::Event::Mouse(mouse) if mouse.kind == crossterm::event::MouseEventKind::Moved)
}

/// The wheel's direction, +1 downwards.
fn wheel_direction(mouse: crossterm::event::MouseEvent) -> i16 {
    match mouse.kind {
        crossterm::event::MouseEventKind::ScrollUp => -1,
        _ => 1,
    }
}

/// Sums the wheel events already waiting in the queue, so a trackpad
/// gesture is one move and one redraw instead of thirty. Non-wheel ones
/// are returned to be handled later: swallowing them would mean losing a
/// key.
pub(super) async fn drain_wheel(
    events: &mut crossterm::event::EventStream,
    first: crossterm::event::MouseEvent,
) -> (i16, Option<crossterm::event::Event>) {
    let mut total = wheel_direction(first);
    loop {
        // Without waiting: only what has already arrived.
        let Ok(Some(Ok(event))) = tokio::time::timeout(std::time::Duration::ZERO, tokio_stream::StreamExt::next(events)).await
        else {
            return (total, None);
        };
        match event {
            crossterm::event::Event::Mouse(mouse) if is_wheel(mouse) => total += wheel_direction(mouse),
            other => return (total, Some(other)),
        }
    }
}

/// Folds the rail away, or unfolds it back to the width it had before —
/// remembered in `restored`, so a rail the user widened does not come back
/// as the default.
pub(super) fn toggle_sidebar(current: u16, restored: &mut u16) -> u16 {
    if current > sidebar::COLLAPSED_WIDTH {
        *restored = current;
        return sidebar::COLLAPSED_WIDTH;
    }
    *restored
}

/// What a key asks of size mode, if anything. The same in both
/// tabs: entering and leaving, and moving each edge.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Resize {
    Toggle,
    Exit,
    /// Columns the rail grows (or shrinks, if negative).
    Rail(i16),
    /// Same for the review report.
    Drawer(i16),
}

/// With the mode off only `s` means anything: the arrows still belong to
/// whatever moves the selection.
pub(super) fn resize_key(key: crossterm::event::KeyEvent, active: bool) -> Option<Resize> {
    use crossterm::event::{KeyCode, KeyEventKind};
    if key.kind != KeyEventKind::Press {
        return None;
    }
    match (key.code, active) {
        (KeyCode::Char('s'), _) => Some(Resize::Toggle),
        (KeyCode::Esc, true) => Some(Resize::Exit),
        (KeyCode::Left, true) => Some(Resize::Rail(-2)),
        (KeyCode::Right, true) => Some(Resize::Rail(2)),
        (KeyCode::Up, true) => Some(Resize::Drawer(2)),
        (KeyCode::Down, true) => Some(Resize::Drawer(-2)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pointer_moving_without_a_button_is_a_bare_move() {
        use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let at = |kind| Event::Mouse(MouseEvent { kind, column: 3, row: 4, modifiers: KeyModifiers::NONE });
        assert!(is_bare_move(&at(MouseEventKind::Moved)));
        assert!(!is_bare_move(&at(MouseEventKind::Drag(MouseButton::Left))), "a drag moves an edge or a selection");
        assert!(!is_bare_move(&at(MouseEventKind::Down(MouseButton::Left))));
        assert!(!is_bare_move(&Event::FocusGained));
    }

    #[test]
    fn a_paste_is_one_line_of_what_was_pasted() {
        // Pasted, each newline was an Enter: the first line went off as the
        // question and the rest were shortcuts, `q` among them.
        assert_eq!(pasted_line("App móvil 1/28\r\n\nDescripción\tFase"), "App móvil 1/28  Descripción Fase");
    }


    #[test]
    fn a_burst_of_events_is_one_movement() {
        // The trackpad sends a burst per gesture and each event redrew: it
        // looked jerky and jumped down at once. Summed, the burst is a single
        // move and a single redraw.
        let mut wheel = super::Wheel::default();

        let rows = wheel.add(12);

        assert_eq!(rows, Some(4), "doce eventos seguidos, cuatro filas de una vez");
    }

    #[test]
    fn a_trackpad_gesture_does_not_run_away_with_the_list() {
        // A trackpad gesture sends dozens of events: at one row each,
        // a brush scrolls half the screen. It takes a few to move one
        // row, and the rest is saved for the next.
        let mut wheel = super::Wheel::default();

        let moved: i16 = (0..9).filter_map(|_| wheel.add(1)).sum();

        assert_eq!(moved, 3, "nueve eventos sueltos, tres filas");
    }

    #[test]
    fn changing_direction_does_not_carry_the_leftovers() {
        // What was saved going down can't be subtracted when starting to go up:
        // the first brush upwards would stay still.
        let mut wheel = super::Wheel::default();

        let _ = wheel.add(1);
        let up: Vec<i16> = (0..3).filter_map(|_| wheel.add(-1)).collect();

        assert_eq!(up, vec![-1], "los tres primeros hacia arriba mueven una fila");
    }

    #[test]
    fn ctrl_c_gets_you_out_from_anywhere() {
        // In raw mode Ctrl+C sends no signal: it arrives as just another
        // key. Without handling it, the only way out was going back to the list
        // and pressing `q` — and in the review panel a bare `c` opens the context,
        // so trying to quit opened a text box.
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);

        assert!(super::quits(ctrl_c, false));
        assert!(super::quits(ctrl_c, true), "también con un cuadro abierto");
    }

    #[test]
    fn q_quits_unless_you_are_writing() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let q = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);

        assert!(super::quits(q, false));
        assert!(!super::quits(q, true), "escribiendo, una q es una q");
    }

    #[test]
    fn an_ordinary_c_is_not_a_way_out() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        assert!(!super::quits(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE), false));
    }

    #[test]
    fn folding_and_unfolding_returns_the_width_the_user_had_chosen() {
        let mut restored = sidebar::DEFAULT_WIDTH;

        let collapsed = toggle_sidebar(40, &mut restored);
        assert_eq!(collapsed, sidebar::COLLAPSED_WIDTH);
        assert_eq!(toggle_sidebar(collapsed, &mut restored), 40, "vuelve a 40, no al ancho por defecto");
    }

    #[test]
    fn folding_twice_does_not_lose_the_remembered_width() {
        // Collapsing an already-collapsed rail must not record the stub as the
        // width to restore, which would leave it stuck folded.
        let mut restored = 40;

        let once = toggle_sidebar(sidebar::COLLAPSED_WIDTH, &mut restored);
        assert_eq!(once, 40);
        assert_eq!(restored, 40);
    }

    fn key(code: crossterm::event::KeyCode) -> crossterm::event::KeyEvent {
        crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE)
    }

    #[test]
    fn s_toggles_the_resize_mode_from_either_side() {
        use crossterm::event::KeyCode;
        assert_eq!(resize_key(key(KeyCode::Char('s')), false), Some(Resize::Toggle));
        assert_eq!(resize_key(key(KeyCode::Char('s')), true), Some(Resize::Toggle));
    }

    #[test]
    fn the_arrows_only_move_edges_while_the_mode_is_on() {
        use crossterm::event::KeyCode;
        // Off, they belong to whatever moves the selection, which is what's
        // expected of them in a list.
        assert_eq!(resize_key(key(KeyCode::Left), false), None);
        assert_eq!(resize_key(key(KeyCode::Left), true), Some(Resize::Rail(-2)));
        assert_eq!(resize_key(key(KeyCode::Up), true), Some(Resize::Drawer(2)));
        assert_eq!(resize_key(key(KeyCode::Esc), true), Some(Resize::Exit));
        assert_eq!(resize_key(key(KeyCode::Esc), false), None);
    }
}
