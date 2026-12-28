//! One turn while attached to a terminal: drawn inside the right column (the
//! emulator in `screen` turns the pty's escape sequences into a grid, so its
//! "clear the screen" can no longer wipe the rail), then one thing waited
//! for and handled. Split out of `tui/mod.rs`.

use crossterm::event::{Event, EventStream, KeyEvent, MouseEvent};
use tokio_stream::StreamExt;

use super::nav::{self, Routed, Tab};
use super::panels::Rail;
use super::rail::{self, RailMouse};
use super::screen::{self, Screen};
use super::switch::open_and_attach;
use super::terminals::{self, Session};
use super::{ci_notice, Attached, Mode};

/// What the attached terminal shares with the loop.
pub(super) struct AttachedTurn<'a> {
    pub(super) items: &'a mut Vec<terminals::TerminalInfo>,
    pub(super) selected: &'a mut usize,
    pub(super) status: &'a mut String,
    /// What's being searched for in what already scrolled out, while typing.
    pub(super) searching: &'a mut Option<String>,
    pub(super) rail: Rail<'a>,
    /// The profile's shell a new terminal opens with, and where.
    pub(super) shell: Option<&'a str>,
    pub(super) cwd: &'a str,
    /// Set to false after an event that changed nothing on screen.
    pub(super) redraw: &'a mut bool,
}

/// What the turn asks of the loop.
pub(super) enum Next {
    Stay,
    Switch(Tab),
    To(Mode),
}

pub(super) async fn turn(
    attached: &mut Attached,
    mut tab: AttachedTurn<'_>,
    terminal: &mut ratatui::DefaultTerminal,
    events: &mut EventStream,
    draw_now: bool,
) -> std::io::Result<Next> {
    let Attached { session, screen } = attached;
    if draw_now {
        let (items, selected, width, status, searching) = (&*tab.items, *tab.selected, *tab.rail.width, &*tab.status, tab.searching.as_deref());
        let shown: &Screen = screen;
        terminal.draw(|f| {
            nav::draw(f, f.area(), Tab::Terminals);
            terminals::draw_attached(f, nav::panel_area(f.area()), items, selected, width, status, shown, searching)
        })?;
    }
    // The pty must wrap to the box it is painted in, and that box changes
    // whenever the window or the rail does.
    let area = terminal_area(&tab, terminal)?;
    if session.own_size() != (area.height, area.width) {
        session.resize(area.height, area.width);
    }
    // Drawn at the size the terminal really has, which is another client's
    // while that one is the one in use.
    let (rows, cols) = session.grid();
    screen.resize(rows, cols);
    tokio::select! {
        _ = ci_notice::changed() => Ok(Next::Stay),
        maybe_event = events.next() => {
            let Some(Ok(event)) = maybe_event else { return Ok(Next::Stay) };
            on_event((session, screen), &mut tab, terminal, events, event).await
        }
        Some(event) = session.events_rx.recv() => {
            session.apply_waiting(event, screen);
            Ok(Next::Stay)
        }
        _ = &mut session.exit_rx => back_to_list(&mut tab).await,
    }
}

fn terminal_area(tab: &AttachedTurn<'_>, terminal: &ratatui::DefaultTerminal) -> std::io::Result<ratatui::layout::Rect> {
    Ok(terminals::terminal_area(nav::panel_size(terminal)?, *tab.rail.width, tab.status))
}

/// Back to the list, read again.
async fn back_to_list(tab: &mut AttachedTurn<'_>) -> std::io::Result<Next> {
    terminals::reload(tab.items, tab.selected).await;
    Ok(Next::To(Mode::List))
}

async fn on_event(
    (session, screen): (&mut Session, &mut Screen),
    tab: &mut AttachedTurn<'_>,
    terminal: &mut ratatui::DefaultTerminal,
    events: &mut EventStream,
    event: Event,
) -> std::io::Result<Next> {
    let event = match nav::route(event, terminal.size()?.width) {
        Routed::Panel(event) => event,
        Routed::Switch(to) => return Ok(Next::Switch(to)),
        Routed::Ignored => return Ok(Next::Stay),
    };
    // A bare move is still handed to a program that asked for the mouse,
    // but draws nothing: what it changes arrives as its output.
    if rail::is_bare_move(&event) {
        *tab.redraw = false;
    }
    match event {
        Event::Key(key) => on_key((session, screen), tab, terminal, key).await,
        Event::Paste(text) => {
            session.paste(&text, screen.wants_bracketed_paste());
            Ok(Next::Stay)
        }
        Event::Mouse(mouse) => on_mouse((session, screen), tab, terminal, events, mouse).await,
        _ => Ok(Next::Stay),
    }
}

async fn on_key((session, screen): (&mut Session, &mut Screen), tab: &mut AttachedTurn<'_>, terminal: &ratatui::DefaultTerminal, key: KeyEvent) -> std::io::Result<Next> {
    // With the search open the keys are its own.
    if let Some(term) = tab.searching.take() {
        let (left, notice) = screen::search_key(screen, term, key.code);
        *tab.searching = left;
        *tab.status = notice;
        return Ok(Next::Stay);
    }
    if terminals::is_search_key(key) {
        *tab.searching = Some(String::new());
        return Ok(Next::Stay);
    }
    if terminals::is_detach_key(key) {
        return back_to_list(tab).await;
    }
    // Reserved before the pty sees it, so a new agent can be opened without
    // first going back.
    if terminals::is_new_agent_key(key) {
        return open_another(tab, terminal).await;
    }
    // Look at what already scrolled out, as on the desktop and the phone.
    // It isn't sent to the program: it's this panel's view that moves.
    if let Some(lines) = terminals::scrollback_keys(key) {
        screen.scroll_back(lines);
        return Ok(Next::Stay);
    }
    session.send_key(key);
    Ok(Next::Stay)
}

async fn open_another(tab: &mut AttachedTurn<'_>, terminal: &ratatui::DefaultTerminal) -> std::io::Result<Next> {
    let area = terminal_area(tab, terminal)?;
    let cwd = terminals::cwd_for_new(tab.items, *tab.selected, tab.cwd);
    match open_and_attach(&cwd, tab.shell, area, tab.items, tab.selected).await {
        Ok(Some(next)) => Ok(Next::To(next)),
        Ok(None) => Ok(Next::Stay),
        Err(message) => {
            *tab.status = message;
            Ok(Next::To(Mode::List))
        }
    }
}

async fn on_mouse(
    (session, screen): (&mut Session, &mut Screen),
    tab: &mut AttachedTurn<'_>,
    terminal: &ratatui::DefaultTerminal,
    events: &mut EventStream,
    mouse: MouseEvent,
) -> std::io::Result<Next> {
    let area = terminal_area(tab, terminal)?;
    // Handed to the remote program while it has asked for the mouse: vim and
    // htop are unusable without it. Only on its own screen: the rail keeps
    // its clicks, so another terminal can still be chosen.
    let is_for_program = terminals::is_for_program((screen.wants_mouse(), *tab.rail.dragging), mouse, area);
    if is_for_program {
        send_mouse(session, mouse, area);
        return Ok(Next::Stay);
    }
    // Without a program asking for the mouse, the wheel is the same as
    // ⇧PgUp: look at what already scrolled out. The scrollback counts the
    // other way, backwards.
    let is_scrollback = rail::is_wheel(mouse) && !screen.wants_mouse();
    if is_scrollback {
        let (burst, _) = rail::drain_wheel(events, mouse).await;
        screen.scroll_back(-i32::from(burst * rail::LINES_PER_EVENT));
        return Ok(Next::Stay);
    }
    // The rail is still on screen while attached, so it still folds,
    // resizes and — clicking another row — switches to that terminal, as in
    // the list.
    let rows = tab.items.len();
    let rail = RailMouse::over(terminal, (&mut *tab.rail.width, &mut *tab.rail.restored, &mut *tab.rail.dragging), rows)?;
    match terminals::rail_click(rail, mouse, tab.items, tab.selected, area, (tab.cwd, tab.shell)).await {
        Some(Ok(next)) => {
            tab.status.clear();
            Ok(Next::To(next))
        }
        Some(Err(message)) => {
            *tab.status = message;
            Ok(Next::To(Mode::List))
        }
        None => Ok(Next::Stay),
    }
}

/// The click or move, as the program asked to hear it, at its own cell.
fn send_mouse(session: &Session, mouse: MouseEvent, area: ratatui::layout::Rect) {
    let Some(bytes) = screen::encode_mouse(mouse.kind, mouse.column - area.x, mouse.row - area.y) else { return };
    session.write(bytes);
}
