//! El raíl izquierdo visto desde el ratón: plegar, arrastrar el divisor y
//! elegir fila. Lo comparten la lista de terminales y la review, y estaba en
//! `mod.rs`, que se pasaba del presupuesto de tamaño.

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

/// Si una tecla pide salir de la aplicación. Ctrl+C siempre, porque en modo
/// crudo no manda ninguna señal y sin esto no hay forma de salir del panel de
/// review; `q` sólo cuando no estás escribiendo, que si no una q es una q.
pub(super) fn quits(key: crossterm::event::KeyEvent, typing: bool) -> bool {
    use crossterm::event::{KeyCode, KeyModifiers};

    let is_ctrl_c = key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
    is_ctrl_c || (!typing && key.code == KeyCode::Char('q'))
}

/// La rueda, con la cuenta de lo que aún no ha llegado a una fila. Un gesto de
/// trackpad manda decenas de eventos y a fila por evento un roce se lleva media
/// pantalla; así hacen falta varios para mover una, y el sobrante espera al
/// siguiente. Es la misma en los tres paneles a propósito: la rueda tiene que
/// sentirse igual mires lo que mires.
#[derive(Default)]
pub(super) struct Wheel {
    pending: i16,
}

impl Wheel {
    /// Cuántas filas pide mover lo que ha llegado de la rueda: un evento
    /// suelto o la ráfaga entera de un gesto, ya sumada.
    pub(super) fn add(&mut self, direction: i16) -> Option<i16> {
        /// Eventos por fila. A uno, un gesto de trackpad se lleva media
        /// pantalla; a cuatro se queda corto y hay que insistir. Es el número
        /// que hay que tocar si el desplazamiento no se siente bien.
        const PER_ROW: i16 = 3;

        // Al cambiar de sentido se empieza de cero: lo guardado de bajar
        // restado al subir dejaría el primer roce sin efecto.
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

/// Si un evento del ratón es de la rueda. La cuenta de cuánto mover la lleva
/// `rail::Wheel`, que vive lo que la sesión.
pub(super) fn is_wheel(mouse: crossterm::event::MouseEvent) -> bool {
    matches!(mouse.kind, crossterm::event::MouseEventKind::ScrollUp | crossterm::event::MouseEventKind::ScrollDown)
}

/// El sentido de la rueda, +1 hacia abajo.
fn wheel_direction(mouse: crossterm::event::MouseEvent) -> i16 {
    match mouse.kind {
        crossterm::event::MouseEventKind::ScrollUp => -1,
        _ => 1,
    }
}

/// Suma los eventos de rueda que ya están esperando en la cola, para que un
/// gesto de trackpad sea un movimiento y un repintado en vez de treinta. Los
/// que no son de rueda se devuelven para atenderlos después: tragárselos sería
/// perder una tecla.
pub(super) async fn drain_wheel(
    events: &mut crossterm::event::EventStream,
    first: crossterm::event::MouseEvent,
) -> (i16, Option<crossterm::event::Event>) {
    let mut total = wheel_direction(first);
    loop {
        // Sin esperar: sólo lo que ya ha llegado.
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

/// Qué pide una tecla al modo tamaño, si es que le pide algo. Lo mismo en las
/// dos pestañas: entrar y salir, y mover cada borde.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Resize {
    Toggle,
    Exit,
    /// Columnas que crece (o mengua, en negativo) el raíl.
    Rail(i16),
    /// Lo mismo para el informe de la review.
    Drawer(i16),
}

/// Con el modo apagado solo `s` significa algo: las flechas siguen siendo de
/// quien mueve la selección.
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
    fn a_paste_is_one_line_of_what_was_pasted() {
        // Pasted, each newline was an Enter: the first line went off as the
        // question and the rest were shortcuts, `q` among them.
        assert_eq!(pasted_line("App móvil 1/28\r\n\nDescripción\tFase"), "App móvil 1/28  Descripción Fase");
    }


    #[test]
    fn a_burst_of_events_is_one_movement() {
        // El trackpad manda una ráfaga por gesto y cada evento repintaba: se
        // veía a tirones y bajaba de golpe. Sumada, la ráfaga es un solo
        // movimiento y un solo repintado.
        let mut wheel = super::Wheel::default();

        let rows = wheel.add(12);

        assert_eq!(rows, Some(4), "doce eventos seguidos, cuatro filas de una vez");
    }

    #[test]
    fn a_trackpad_gesture_does_not_run_away_with_the_list() {
        // Un gesto de trackpad manda decenas de eventos: a una fila cada uno,
        // un roce se lleva media pantalla. Hacen falta unos cuantos para
        // mover una fila, y el resto se guarda para el siguiente.
        let mut wheel = super::Wheel::default();

        let moved: i16 = (0..9).filter_map(|_| wheel.add(1)).sum();

        assert_eq!(moved, 3, "nueve eventos sueltos, tres filas");
    }

    #[test]
    fn changing_direction_does_not_carry_the_leftovers() {
        // Lo guardado de bajar no puede restarse al empezar a subir: el
        // primer roce hacia arriba se quedaría quieto.
        let mut wheel = super::Wheel::default();

        let _ = wheel.add(1);
        let up: Vec<i16> = (0..3).filter_map(|_| wheel.add(-1)).collect();

        assert_eq!(up, vec![-1], "los tres primeros hacia arriba mueven una fila");
    }

    #[test]
    fn ctrl_c_gets_you_out_from_anywhere() {
        // En modo crudo Ctrl+C no manda ninguna señal: llega como una tecla
        // más. Sin atenderla, la única salida era volver a la lista y pulsar
        // `q` — y en el panel de review, `c` a secas abre el contexto, así que
        // intentar salir abría un cuadro de texto.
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
        // Apagado son de quien mueve la selección, que es lo que se espera de
        // ellas en una lista.
        assert_eq!(resize_key(key(KeyCode::Left), false), None);
        assert_eq!(resize_key(key(KeyCode::Left), true), Some(Resize::Rail(-2)));
        assert_eq!(resize_key(key(KeyCode::Up), true), Some(Resize::Drawer(2)));
        assert_eq!(resize_key(key(KeyCode::Esc), true), Some(Resize::Exit));
        assert_eq!(resize_key(key(KeyCode::Esc), false), None);
    }
}
