//! Full-screen panel mode: a navigable list of terminals/agents, with
//! inline attach (returns to the list when the remote session ends), plus a
//! Review tab for running AI code reviews without leaving the terminal.

mod add_project;
mod browse;
mod changes;
mod ci_notice;
mod code_search;
mod code_selection;
mod delete_task;
mod diff_view;
mod dock;
mod dock_list;
mod in_flight;
mod drawer;
mod listing;
mod nav;
mod new_task;
mod pane;
mod panels;
mod review;
mod rail;
mod screen;
mod settle;
mod shortcuts;
mod sidebar;
mod switch;
mod rail_filter;
pub(crate) mod tasks;
mod terminals;
mod terminal_keys;
mod terminal_session;
#[cfg(test)]
mod test_screen;

use nav::{Routed, Tab};
use switch::{enter, open_and_attach};
use rail::{toggle_sidebar, RailMouse};
use crossterm::{execute, event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, EventStream, KeyCode, KeyEventKind,
}};
use tokio_stream::StreamExt;

use review::ReviewState;
use crate::i18n::{t, tf};

/// The live pty and the grid its bytes are painted into. Boxed inside `Mode`
/// because it dwarfs the other variants, which would otherwise pay its size.
struct Attached {
    session: terminals::Session,
    screen: screen::Screen,
}

enum Mode {
    List,
    Attached(Box<Attached>),
    Review,
    /// Tasks, Docker or Notes.
    Panel(Box<panels::Panel>),
}

pub async fn run() -> std::io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    // Dragging the rail's divider needs mouse events. It is turned off again
    // while attached, so the remote program keeps its own mouse handling.
    let _ = execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste);
    let result = run_app(&mut terminal).await;
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::try_restore()?;
    result
}

async fn run_app(terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<()> {
    // The bar tells when a pull request's CI passes or fails, in every tab.
    ci_notice::follow();
    let mut events = EventStream::new();
    let mut wheel = rail::Wheel::default();
    let mut mode = Mode::List;
    // Filled when the first listing lands (`listing`, below): the panel is
    // drawn at once instead of waiting for the daemon to answer.
    let mut items: Vec<terminals::TerminalInfo> = Vec::new();
    let mut selected: usize = 0;
    let mut refresh = tokio::time::interval(std::time::Duration::from_secs(2));
    let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
    let mut review = ReviewState::new(cwd.clone());
    let mut shelf = switch::Shelf::default();
    let mut sidebar_width = sidebar::DEFAULT_WIDTH;
    // The width to come back to, so unfolding returns the rail the user had
    // sized rather than the default.
    let mut restored_width = sidebar::DEFAULT_WIDTH;
    let mut dragging_divider = false;
    // The review drawer's edge, dragged separately from the rail's.
    let mut dragging_drawer = false;
    // What's being searched for in what already scrolled out, while typing. Lives
    // here because while the search is open the keys are its own, not the program's.
    let mut searching: Option<String> = None;
    // The saved profiles, from the same file the desktop writes, and
    // which one will be used when opening the next one. Read once: they change little
    // and rereading them per frame would mean one file read per frame.
    // In size mode the arrows move the edges instead of the selection, which
    // is the only way to change them without a mouse.
    let mut resizing = false;
    // The name being typed, while a terminal is being renamed.
    let mut renaming: Option<String> = None;
    let profiles = bento_core::profiles::list();
    let mut profile: Option<usize> = None;
    let mut status = String::new();

    // The selected terminal, shown live while browsing the list, once its
    // row stays picked: connecting to each row on the way made a held arrow
    // lag. One that could not be reached is not tried again in a loop.
    let mut preview: Option<terminals::Preview> = None;
    let mut preview_settle: settle::Settle<String> = settle::Settle::default();
    let mut unreachable: Option<String> = None;
    // The list read again on the tick, off the loop.
    let mut listing: in_flight::InFlight<Vec<terminals::TerminalInfo>> = in_flight::InFlight::default();
    listing.start(async { terminals::fetch_terminals().await.unwrap_or_default() });
    // A rename is saved off the loop too; the list that comes back after the
    // latest one is what is shown.
    let mut renamed: in_flight::Latest<Vec<terminals::TerminalInfo>> = in_flight::Latest::default();
    // False after an event that changed nothing on screen: the pointer
    // moving reports every cell it crosses.
    let mut redraw = true;

    loop {
        let draw_now = std::mem::replace(&mut redraw, true);
        if !matches!(mode, Mode::List) {
            preview = None;
        }
        match &mut mode {
            Mode::List => {
                // Choosing a row shows that terminal as it is right now, like
                // the app does; Enter is only needed to type in it.
                let wanted = items.get(selected).map(|item| item.pty_id.clone());
                let is_showing_it = preview.as_ref().map(|shown| &shown.pty_id) == wanted.as_ref();
                match &wanted {
                    None => {
                        preview = None;
                        preview_settle.forget();
                    }
                    Some(pty_id) if !is_showing_it && unreachable.as_ref() != Some(pty_id) => preview_settle.want(pty_id.clone(), std::time::Instant::now()),
                    Some(_) => {}
                }
                // Another row's terminal is not shown under this one meanwhile.
                let shown = preview.as_ref().filter(|_| is_showing_it).map(|shown| &shown.screen);
                if draw_now { terminal.draw(|f| {
                    nav::draw(f, f.area(), Tab::Terminals);
                    terminals::draw_list(
                        f, nav::panel_area(f.area()), &items, selected, sidebar_width, &status,
                        terminals::ListState {
                            profile: profile.map(|index| profiles[index].name.as_str()),
                            resizing,
                            renaming: renaming.as_deref(),
                            preview: shown,
                        },
                    )
                })?; }
                let preview_due = preview_settle.deadline();
                tokio::select! {
                    _ = ci_notice::changed() => {}
                    _ = settle::until(preview_due) => {
                        let due = preview_settle.take_due(std::time::Instant::now());
                        let picked = due.filter(|pty_id| items.get(selected).is_some_and(|item| item.pty_id == *pty_id));
                        if let Some(pty_id) = picked {
                            preview = terminals::Preview::open(&pty_id).await;
                            unreachable = preview.is_none().then_some(pty_id);
                        }
                    }
                    _ = terminals::Preview::changed(&mut preview) => {}
                    _ = refresh.tick() => {
                        listing.start(async { terminals::fetch_terminals().await.unwrap_or_default() });
                    }
                    fetched = listing.arrived() => terminals::listed(&mut items, &mut selected, fetched),
                    fetched = renamed.arrived() => terminals::listed(&mut items, &mut selected, fetched),
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        if rail::is_bare_move(&event) {
                            redraw = false;
                            continue;
                        }
                        if let Event::Key(key) = event {
                            if rail::quits(key, renaming.is_some()) {
                                return Ok(());
                            }
                        }
                        // While typing a name, the keys are its own.
                        if let (Event::Key(key), Some(name)) = (&event, renaming.take()) {
                            renaming = match terminals::rename_key(name, key.code) {
                                terminals::Rename::Typing(name) => Some(name),
                                terminals::Rename::Cancel => None,
                                terminals::Rename::Save(name) => {
                                    // Shown at once; the daemon's list follows.
                                    if let Some(pty_id) = terminals::retitle(&mut items, selected, &name) {
                                        renamed.start(async move {
                                            let _ = terminals::rename_terminal(&pty_id, &name).await;
                                            terminals::fetch_terminals().await.unwrap_or_default()
                                        });
                                    }
                                    None
                                }
                            };
                            continue;
                        }
                        // Size mode eats the arrows while it's
                        // on, so it goes before anyone else.
                        if let Event::Key(key) = event {
                            let total = nav::panel_size(terminal)?.width;
                            match rail::resize_key(key, resizing) {
                                Some(rail::Resize::Toggle) => { resizing = !resizing; continue }
                                Some(rail::Resize::Exit) => { resizing = false; continue }
                                Some(rail::Resize::Rail(delta)) => {
                                    sidebar_width = sidebar::width_after_nudge(sidebar_width, delta, total);
                                    continue;
                                }
                                // The report belongs to the other tab.
                                Some(rail::Resize::Drawer(_)) => continue,
                                None => {}
                            }
                        }
                        match event {
                            // The wheel walks the list: the rail only handles
                            // clicks, so turning it did nothing.
                            Event::Mouse(mouse) if rail::is_wheel(mouse) => {
                                let (burst, _) = rail::drain_wheel(&mut events, mouse).await;
                                if let Some(step) = wheel.add(burst) {
                                    selected = terminals::scrolled(selected, items.len(), step);
                                }
                            }
                            // A click on the rail does the same here as
                            // attached: picking a row opens that terminal, the
                            // button opens a new one and enters it.
                            Event::Mouse(mouse) => {
                                // The area is computed first: the rail borrows
                                // the width for the duration of the click.
                                let area = terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status);
                                let shell = profile.map(|index| profiles[index].shell.as_str());
                                // A click on the terminal shown goes into it (and reaches its program); elsewhere it is the rail's.
                                let next = match switch::click_preview(mouse, area, items.get(selected), preview.as_ref()).await { Some(next) => Some(next), None => terminals::rail_click(RailMouse::over(terminal, (&mut sidebar_width, &mut restored_width, &mut dragging_divider), items.len())?, mouse, &mut items, &mut selected, area, (&cwd, shell)).await };
                                match next {
                                    Some(Ok(next)) => { status.clear(); mode = next; }
                                    Some(Err(message)) => { status = message; mode = Mode::List; }
                                    None => {}
                                }
                            }
                            Event::Key(key) => {
                                if key.kind != KeyEventKind::Press { continue; }
                                match key.code {
                                    KeyCode::Up => selected = selected.saturating_sub(1),
                                    KeyCode::Down => {
                                        if selected + 1 < items.len() { selected += 1; }
                                    }
                                    KeyCode::Enter => {
                                        if let Some(item) = items.get(selected) {
                                            let area = terminals::terminal_area(
                                                nav::panel_size(terminal)?, sidebar_width, &status,
                                            );
                                            match terminals::attach_to(&item.pty_id, area).await {
                                                Ok(next) => { status.clear(); mode = next; }
                                                Err(message) => status = message,
                                            }
                                        }
                                    }
                                    // A new agent is worth seeing immediately, so the
                                    // list is refetched now instead of waiting for the
                                    // next refresh tick, and the new row is selected.
                                    // A failure is reported: swallowing it made the key
                                    // look dead whenever the daemon was down.
                                    KeyCode::Char('n') => match terminals::new_agent(&terminals::cwd_for_new(&items, selected, &cwd), profile.map(|index| profiles[index].shell.as_str())).await {
                                        Ok((fetched, index)) => {
                                            status.clear();
                                            items = fetched;
                                            if let Some(index) = index { selected = index; }
                                        }
                                        Err(message) => status = message,
                                    },
                                    // Close the selected one. The
                                    // desktop and the phone already could; this
                                    // was the only one that could only open them.
                                    // `d`, as it removes in every other tab; `k` from before.
                                    KeyCode::Char('d' | 'k') => {
                                        if let Some(item) = items.get(selected) {
                                            match terminals::close_terminal(&item.pty_id).await {
                                                Ok(()) => {
                                                    selected = terminals::selection_after_close(items.len(), selected);
                                                    items = terminals::fetch_terminals().await.unwrap_or_default();
                                                    status.clear();
                                                }
                                                Err(error) => status = tf("No se pudo cerrar: {error}", &[("error", &error)]),
                                            }
                                        }
                                    }
                                    // Rename the selected one, starting from
                                    // the name it already has.
                                    KeyCode::Char('r') => {
                                        if items.get(selected).is_some() {
                                            renaming = Some(String::new());
                                        }
                                    }
                                    // Jump to a terminal by its number, which
                                    // is the one painted on the rail.
                                    KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                                        let index = c as usize - '1' as usize;
                                        if index < items.len() { selected = index; }
                                    }
                                    // Which profile to open the next one with, cycling
                                    // through the list. Same gesture as
                                    // picking an agent in the review tab.
                                    KeyCode::Char('p') => {
                                        // Staying silent when there are none is the
                                        // same as being broken, seen from outside.
                                        status = match profiles.is_empty() {
                                            true => t("no hay perfiles guardados (créalos en el escritorio con ⌘P)").to_string(),
                                            false => String::new(),
                                        };
                                        profile = terminals::next_profile(profiles.len(), profile);
                                    }
                                    KeyCode::Char('b') => {
                                        sidebar_width = toggle_sidebar(sidebar_width, &mut restored_width);
                                    }
                                    KeyCode::Tab | KeyCode::BackTab => {
                                        let by = nav::cycle(key).unwrap_or(1);
                                        mode = enter(Tab::Terminals.step(by), &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await;
                                    }
                                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            // The terminal is drawn inside the right column: the emulator in
            // `screen` turns the pty's escape sequences into a grid, so its
            // "clear the screen" can no longer wipe the rail. No alt-screen
            // juggling either — the panel never gives up the screen now.
            Mode::Attached(attached) => {
                let Attached { session, screen } = &mut **attached;
                if draw_now {
                    terminal.draw(|f| {
                        nav::draw(f, f.area(), Tab::Terminals);
                        terminals::draw_attached(
                            f, nav::panel_area(f.area()), &items, selected, sidebar_width, &status, screen, searching.as_deref(),
                        )
                    })?;
                }

                // The pty must wrap to the box it is painted in, and that box
                // changes whenever the window or the rail does.
                let area = terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status);
                if session.own_size() != (area.height, area.width) {
                    session.resize(area.height, area.width);
                }
                // Drawn at the size the terminal really has, which is another
                // client's while that one is the one in use.
                let (rows, cols) = session.grid();
                screen.resize(rows, cols);

                tokio::select! {
                    _ = ci_notice::changed() => {}
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        // A bare move is still handed to a program that asked
                        // for the mouse, but draws nothing: what it changes
                        // arrives as its output.
                        if rail::is_bare_move(&event) {
                            redraw = false;
                        }
                        match event {
                            // With the search open the keys are its own.
                            Event::Key(key) if searching.is_some() => {
                                let term = searching.take().unwrap_or_default();
                                let (left, aviso) = screen::search_key(screen, term, key.code);
                                searching = left;
                                status = aviso;
                            }
                            Event::Key(key) if terminals::is_search_key(key) => {
                                searching = Some(searching.take().unwrap_or_default());
                            }
                            Event::Key(key) if terminals::is_detach_key(key) => {
                                mode = Mode::List;
                                terminals::reload(&mut items, &mut selected).await;
                            }
                            // Reserved before the pty sees it, so a new agent
                            // can be opened without first going back.
                            Event::Key(key) if terminals::is_new_agent_key(key) => {
                                let area = terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status);
                                let shell = profile.map(|index| profiles[index].shell.as_str());
                                match open_and_attach(&terminals::cwd_for_new(&items, selected, &cwd), shell, area, &mut items, &mut selected).await {
                                    Ok(Some(next)) => mode = next,
                                    Ok(None) => {}
                                    Err(message) => { status = message; mode = Mode::List; }
                                }
                            }
                            // Look at what already scrolled out, as on the desktop and
                            // the phone. It isn't sent to the program: it's this
                            // panel's view that moves.
                            Event::Key(key) if terminals::scrollback_keys(key).is_some() => {
                                if let Some(lines) = terminals::scrollback_keys(key) {
                                    screen.scroll_back(lines);
                                }
                            }
                            Event::Key(key) => session.send_key(key), Event::Paste(text) => session.paste(&text, screen.wants_bracketed_paste()),
                            // Handed to the remote program while it has asked
                            // for the mouse: vim and htop are unusable without
                            // it. Only on its own screen: the rail keeps its
                            // clicks, so another terminal can still be chosen.
                            Event::Mouse(mouse) if terminals::is_for_program(
                                (screen.wants_mouse(), dragging_divider),
                                mouse,
                                terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status),
                            ) => {
                                let area = terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status);
                                if let Some(bytes) = screen::encode_mouse(mouse.kind, mouse.column - area.x, mouse.row - area.y) {
                                    session.write(bytes);
                                }
                            }
                            // Without a program asking for the mouse, the wheel is
                            // the same as ⇧PgUp: look at what already scrolled out. The
                            // scrollback counts the other way, backwards.
                            Event::Mouse(mouse) if rail::is_wheel(mouse) && !screen.wants_mouse() => {
                                let (burst, _) = rail::drain_wheel(&mut events, mouse).await;
                                screen.scroll_back(-i32::from(burst * rail::LINES_PER_EVENT));
                            }
                            // The rail is still on screen while attached, so
                            // it still folds, resizes and — clicking another
                            // row — switches to that terminal.
                            // A click on the rail does the same here as
                            // in the list: picking a row opens that terminal, the
                            // button opens a new one and enters it.
                            Event::Mouse(mouse) => {
                                // The area is computed first: the rail borrows
                                // the width for the duration of the click.
                                let area = terminals::terminal_area(nav::panel_size(terminal)?, sidebar_width, &status);
                                let shell = profile.map(|index| profiles[index].shell.as_str());
                                let rail = RailMouse::over(terminal, (&mut sidebar_width, &mut restored_width, &mut dragging_divider), items.len())?;
                                match terminals::rail_click(rail, mouse, &mut items, &mut selected, area, (&cwd, shell)).await {
                                    Some(Ok(next)) => { status.clear(); mode = next; }
                                    Some(Err(message)) => { status = message; mode = Mode::List; }
                                    None => {}
                                }
                            }
                            _ => {}
                        }
                    }
                    Some(event) = session.events_rx.recv() => session.apply_waiting(event, screen),
                    _ = &mut session.exit_rx => {
                        mode = Mode::List;
                        terminals::reload(&mut items, &mut selected).await;
                    }
                }
            }
            Mode::Review => {
                // Reread on its own when due, without waiting for a key: while
                // you work on the branch, files change by themselves.
                if review.due_for_refresh() {
                    review.request_refresh();
                }
                if draw_now {
                    terminal.draw(|f| {
                        nav::draw(f, f.area(), Tab::Review);
                        review::draw(f, nav::panel_area(f.area()), &review, sidebar_width, resizing)
                    })?;
                }
                tokio::select! {
                    _ = ci_notice::changed() => {}
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        // All of the review's mouse handling in one place: the rail is
                        // the same component here, so collapsing and dragging
                        // can't depend on which panel you're looking at.
                        // The wheel burst, summed before redrawing.
                        if let Event::Mouse(mouse) = event {
                            if rail::is_wheel(mouse) {
                                let (burst, _) = rail::drain_wheel(&mut events, mouse).await;
                                let total = nav::panel_size(terminal)?.width;
                                let step = if mouse.column < sidebar_width { wheel.add(burst) } else { Some(burst * rail::LINES_PER_EVENT) };
                                if let Some(step) = step {
                                    review.scroll_wheel(mouse.column, sidebar_width, total, step);
                                }
                                continue;
                            }
                            let hover_before = review.hover_tip();
                            review::ReviewMouse {
                                width: &mut sidebar_width,
                                restored: &mut restored_width,
                                dragging_rail: &mut dragging_divider,
                                dragging_drawer: &mut dragging_drawer,
                                total: nav::panel_size(terminal)?.width,
                                height: nav::panel_size(terminal)?.height,
                            }
                            .handle(&mut review, mouse)
                            .await;
                            // The pointer moving draws again only when the
                            // tooltip under it changed.
                            let is_quiet_move = mouse.kind == crossterm::event::MouseEventKind::Moved && review.hover_tip() == hover_before;
                            if is_quiet_move {
                                redraw = false;
                            }
                            continue;
                        }
                        // In the review's terminal every key is the agent's
                        // but F12, which comes back, as in a task's dock.
                        if review.in_terminal() {
                            match &event {
                                Event::Key(key) if terminals::is_detach_key(*key) => review.dock.focused = false,
                                Event::Key(key) if key.kind == KeyEventKind::Press => review.terminal_key(*key),
                                Event::Paste(text) => review.dock.paste(text),
                                _ => {}
                            }
                            continue;
                        }
                        // The same size mode as in the list: here there are two
                        // edges to move, the rail's and the report's. Not with a
                        // text box open, since there an "s" is an "s".
                        let typing = review.is_typing();
                        if let Event::Key(key) = event {
                          // Quit, before anything else: in raw mode Ctrl+C
                          // sends no signal, and here there was no other
                          // key that closed the app.
                          if rail::quits(key, typing) {
                              return Ok(());
                          }
                          if !typing {
                            let total = nav::panel_size(terminal)?.width;
                            match rail::resize_key(key, resizing) {
                                Some(rail::Resize::Toggle) => { resizing = !resizing; continue }
                                Some(rail::Resize::Exit) => { resizing = false; continue }
                                Some(rail::Resize::Rail(delta)) => {
                                    sidebar_width = sidebar::width_after_nudge(sidebar_width, delta, total);
                                    continue;
                                }
                                Some(rail::Resize::Drawer(delta)) => { review.nudge_drawer(delta, total); continue }
                                None => {}
                            }
                          }
                        }
                        // Painted before the call, because the call itself
                        // blocks this loop: without a frame in between, a slow
                        // daemon looks like a hang. The header's own count
                        // follows the flag, so the rows stay where the click
                        // handler expects them.
                        if let (Event::Key(key), false) = (&event, typing) {
                            if let Some(by) = nav::cycle(*key) {
                                mode = enter(Tab::Review.step(by), &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await;
                                continue;
                            }
                        }
                        if review.handle_event(event).await {
                            mode = Mode::List;
                        }
                    }
                    // Requests run off this loop now, so a slow daemon no
                    // longer stops the redraw or the keys.
                    // A heartbeat while auto is on: without it, the
                    // loop sleeps until the next key and never rereads.
                    _ = tokio::time::sleep(std::time::Duration::from_millis(500)), if review.auto_refresh() => {}
                    Some(update) = review.next_update() => {
                        match update {
                            review::ReviewUpdate::Stream(event) => review.handle_stream_event(event),
                            review::ReviewUpdate::Work(fetched) => review.apply_fetched(fetched),
                            review::ReviewUpdate::Terminal => {}
                        }
                        // A review opened in a terminal is shown as the
                        // desktop shows it: its report above its agent.
                        if let Some((task, pty)) = review.take_terminal_wanted() {
                            review.show_terminal(&task, &pty).await;
                        }
                    }
                }
            }
            Mode::Panel(panel) => {
                let rail = panels::Rail { width: &mut sidebar_width, restored: &mut restored_width, dragging: &mut dragging_divider };
                match panels::turn(panel, terminal, &mut events, (&mut refresh, &mut wheel), rail).await? {
                    panels::Step::Stay => {}
                    panels::Step::Quit => return Ok(()),
                    panels::Step::Switch(tab) => mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await,
                }
            }
        }
    }
}
