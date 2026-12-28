//! One turn of the Review tab in the panel's loop: drawn, then one thing
//! waited for and handled. Split out of `tui/mod.rs`, as `panels::turn` is
//! for the other tabs.

use crossterm::event::{Event, EventStream, KeyEvent, MouseEvent, MouseEventKind};
use tokio_stream::StreamExt;

use super::nav::{self, Routed, Tab};
use super::panels::{Rail, Step};
use super::review::{self, ReviewState};
use super::{ci_notice, rail, sidebar};

/// What the Review tab shares with the loop.
pub(super) struct ReviewTurn<'a> {
    pub(super) review: &'a mut ReviewState,
    pub(super) rail: Rail<'a>,
    /// The review drawer's edge, dragged separately from the rail's.
    pub(super) dragging_drawer: &'a mut bool,
    /// In size mode the arrows move the edges instead of the selection.
    pub(super) resizing: &'a mut bool,
    pub(super) wheel: &'a mut rail::Wheel,
    /// Set to false after an event that changed nothing on screen.
    pub(super) redraw: &'a mut bool,
}

/// Draws the tab (when `draw_now`) and waits for one thing to happen.
pub(super) async fn turn(mut tab: ReviewTurn<'_>, terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream, draw_now: bool) -> std::io::Result<Step> {
    // Reread on its own when due, without waiting for a key: while you work
    // on the branch, files change by themselves.
    if tab.review.due_for_refresh() {
        tab.review.request_refresh();
    }
    if draw_now {
        let (review, width, resizing) = (&*tab.review, *tab.rail.width, *tab.resizing);
        terminal.draw(|f| {
            nav::draw(f, f.area(), Tab::Review);
            review::draw(f, nav::panel_area(f.area()), review, width, resizing)
        })?;
    }
    tokio::select! {
        _ = ci_notice::changed() => Ok(Step::Stay),
        maybe_event = events.next() => {
            let Some(Ok(event)) = maybe_event else { return Ok(Step::Stay) };
            on_event(&mut tab, terminal, events, event).await
        }
        // Requests run off this loop, so a slow daemon no longer stops the
        // redraw or the keys. A heartbeat while auto is on: without it, the
        // loop sleeps until the next key and never rereads.
        _ = tokio::time::sleep(std::time::Duration::from_millis(500)), if tab.review.auto_refresh() => Ok(Step::Stay),
        Some(update) = tab.review.next_update() => {
            tab.review.apply_update(update).await;
            Ok(Step::Stay)
        }
    }
}

async fn on_event(tab: &mut ReviewTurn<'_>, terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream, event: Event) -> std::io::Result<Step> {
    let event = match nav::route(event, terminal.size()?.width) {
        Routed::Panel(event) => event,
        Routed::Switch(to) => return Ok(Step::Switch(to)),
        Routed::Ignored => return Ok(Step::Stay),
    };
    // All of the review's mouse handling in one place: the rail is the same
    // component here, so collapsing and dragging can't depend on which
    // panel you're looking at.
    if let Event::Mouse(mouse) = event {
        on_mouse(tab, terminal, events, mouse).await?;
        return Ok(Step::Stay);
    }
    // In the review's terminal every key is the agent's but F12, which
    // comes back, as in a task's dock.
    if tab.review.in_terminal() {
        tab.review.terminal_event(&event);
        return Ok(Step::Stay);
    }
    // The same size mode as in the list: here there are two edges to move,
    // the rail's and the report's. Not with a text box open, since there an
    // "s" is an "s".
    let typing = tab.review.is_typing();
    let key = match &event {
        Event::Key(key) => Some(*key),
        _ => None,
    };
    // Quit, before anything else: in raw mode Ctrl+C sends no signal, and
    // here there was no other key that closed the app.
    let quits = key.is_some_and(|key| rail::quits(key, typing));
    if quits {
        return Ok(Step::Quit);
    }
    let total = nav::panel_size(terminal)?.width;
    let shortcut = match key.filter(|_| !typing) {
        Some(key) => shortcut(tab, key, total),
        None => None,
    };
    if let Some(step) = shortcut {
        return Ok(step);
    }
    if tab.review.handle_event(event).await {
        return Ok(Step::Switch(Tab::Terminals));
    }
    Ok(Step::Stay)
}

/// A key the panel takes before the tab: moving the edges in size mode, or
/// going to another tab.
fn shortcut(tab: &mut ReviewTurn<'_>, key: KeyEvent, total: u16) -> Option<Step> {
    match rail::resize_key(key, *tab.resizing) {
        Some(rail::Resize::Toggle) => *tab.resizing = !*tab.resizing,
        Some(rail::Resize::Exit) => *tab.resizing = false,
        Some(rail::Resize::Rail(delta)) => *tab.rail.width = sidebar::width_after_nudge(*tab.rail.width, delta, total),
        Some(rail::Resize::Drawer(delta)) => tab.review.nudge_drawer(delta, total),
        None => return nav::cycle(key).map(|by| Step::Switch(Tab::Review.step(by))),
    }
    Some(Step::Stay)
}

async fn on_mouse(tab: &mut ReviewTurn<'_>, terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream, mouse: MouseEvent) -> std::io::Result<()> {
    let size = nav::panel_size(terminal)?;
    // The wheel burst, summed before redrawing.
    if rail::is_wheel(mouse) {
        let (burst, _) = rail::drain_wheel(events, mouse).await;
        let step = match mouse.column < *tab.rail.width {
            true => tab.wheel.add(burst),
            false => Some(burst * rail::LINES_PER_EVENT),
        };
        if let Some(step) = step {
            tab.review.scroll_wheel(mouse.column, *tab.rail.width, size.width, step);
        }
        return Ok(());
    }
    let hover_before = tab.review.hover_tip();
    review::ReviewMouse {
        width: &mut *tab.rail.width,
        restored: &mut *tab.rail.restored,
        dragging_rail: &mut *tab.rail.dragging,
        dragging_drawer: &mut *tab.dragging_drawer,
        total: size.width,
        height: size.height,
    }
    .handle(tab.review, mouse)
    .await;
    // The pointer moving draws again only when the tooltip under it changed.
    let is_quiet_move = mouse.kind == MouseEventKind::Moved && tab.review.hover_tip() == hover_before;
    if is_quiet_move {
        *tab.redraw = false;
    }
    Ok(())
}
