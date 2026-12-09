//! Full-screen panel mode: a navigable list of terminals/agents, with
//! inline attach (returns to the list when the remote session ends), plus a
//! Review tab for running AI code reviews without leaving the terminal.

mod add_project;
mod browse;
mod changes;
mod code_search;
mod code_selection;
mod delete_task;
mod diff_view;
mod dock;
mod drawer;
mod listing;
mod nav;
mod new_task;
mod pane;
mod panels;
mod review;
mod rail;
mod screen;
mod shortcuts;
mod sidebar;
mod switch;
mod rail_filter;
mod tasks;
mod terminals;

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
    let mut events = EventStream::new();
    let mut wheel = rail::Wheel::default();
    let mut mode = Mode::List;
    let mut items = terminals::fetch_terminals().await.unwrap_or_default();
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
    // Lo que se está buscando en lo que ya salió, mientras se escribe. Vive
    // aquí porque mientras hay buscador las teclas son suyas y no del programa.
    let mut searching: Option<String> = None;
    // Los perfiles guardados, del mismo fichero que escribe el escritorio, y
    // cuál se usará al abrir la siguiente. Se leen una vez: cambian poco y
    // releerlos por fotograma sería un fichero por fotograma.
    // En modo tamaño las flechas mueven los bordes en vez de la selección, que
    // es la única forma de cambiarlos sin ratón.
    let mut resizing = false;
    // El nombre que se está escribiendo, mientras se renombra una terminal.
    let mut renaming: Option<String> = None;
    let profiles = bento_core::profiles::list();
    let mut profile: Option<usize> = None;
    let mut status = String::new();

    // The selected terminal, shown live while browsing the list.
    let mut preview: Option<terminals::Preview> = None;

    loop {
        if !matches!(mode, Mode::List) {
            preview = None;
        }
        match &mut mode {
            Mode::List => {
                // Choosing a row shows that terminal as it is right now, like
                // the app does; Enter is only needed to type in it.
                let wanted = items.get(selected).map(|item| item.pty_id.as_str());
                let is_showing_it = preview.as_ref().map(|shown| shown.pty_id.as_str()) == wanted;
                if !is_showing_it {
                    preview = match wanted {
                        Some(pty_id) => terminals::Preview::open(pty_id).await,
                        None => None,
                    };
                }
                terminal.draw(|f| {
                    nav::draw(f, f.area(), Tab::Terminals);
                    terminals::draw_list(
                        f, nav::panel_area(f.area()), &items, selected, sidebar_width, &status,
                        terminals::ListState {
                            profile: profile.map(|index| profiles[index].name.as_str()),
                            resizing,
                            renaming: renaming.as_deref(),
                            preview: preview.as_ref().map(|shown| &shown.screen),
                        },
                    )
                })?;
                tokio::select! {
                    _ = terminals::Preview::changed(&mut preview) => {}
                    _ = refresh.tick() => {
                        items = terminals::fetch_terminals().await.unwrap_or_default();
                        if selected >= items.len() {
                            selected = items.len().saturating_sub(1);
                        }
                    }
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        if let Event::Key(key) = event {
                            if rail::quits(key, renaming.is_some()) {
                                return Ok(());
                            }
                        }
                        // Escribiendo un nombre, las teclas son suyas.
                        if let (Event::Key(key), Some(name)) = (&event, renaming.take()) {
                            renaming = match terminals::rename_key(name, key.code) {
                                terminals::Rename::Typing(name) => Some(name),
                                terminals::Rename::Cancel => None,
                                terminals::Rename::Save(name) => {
                                    if let Some(item) = items.get(selected) {
                                        let _ = terminals::rename_terminal(&item.pty_id, &name).await;
                                        items = terminals::fetch_terminals().await.unwrap_or_default();
                                    }
                                    None
                                }
                            };
                            continue;
                        }
                        // El modo tamaño se come las flechas mientras está
                        // puesto, así que va antes que nadie.
                        if let Event::Key(key) = event {
                            let total = nav::panel_size(terminal)?.width;
                            match rail::resize_key(key, resizing) {
                                Some(rail::Resize::Toggle) => { resizing = !resizing; continue }
                                Some(rail::Resize::Exit) => { resizing = false; continue }
                                Some(rail::Resize::Rail(delta)) => {
                                    sidebar_width = sidebar::width_after_nudge(sidebar_width, delta, total);
                                    continue;
                                }
                                // El informe es de la otra pestaña.
                                Some(rail::Resize::Drawer(_)) => continue,
                                None => {}
                            }
                        }
                        match event {
                            // La rueda recorre la lista: el raíl sólo atiende
                            // clics, así que girarla no hacía nada.
                            Event::Mouse(mouse) if rail::is_wheel(mouse) => {
                                let (burst, _) = rail::drain_wheel(&mut events, mouse).await;
                                if let Some(step) = wheel.add(burst) {
                                    selected = terminals::scrolled(selected, items.len(), step);
                                }
                            }
                            // Un clic en el raíl hace lo mismo aquí que
                            // conectado: elegir fila abre esa terminal, el
                            // botón abre una nueva y entra en ella.
                            Event::Mouse(mouse) => {
                                // El área se calcula antes: el raíl toma
                                // prestado el ancho mientras dura el clic.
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
                                    // Cerrar el que está seleccionado. El
                                    // escritorio y el móvil ya podían; esta
                                    // era la única que solo sabía abrirlos.
                                    KeyCode::Char('k') => {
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
                                    // Renombrar la seleccionada, empezando por
                                    // el nombre que ya tiene.
                                    KeyCode::Char('r') => {
                                        if items.get(selected).is_some() {
                                            renaming = Some(String::new());
                                        }
                                    }
                                    // Saltar a una terminal por su número, que
                                    // es el que lleva pintado en el raíl.
                                    KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                                        let index = c as usize - '1' as usize;
                                        if index < items.len() { selected = index; }
                                    }
                                    // Con qué perfil abrir la siguiente, dando
                                    // la vuelta a la lista. Mismo gesto que
                                    // elegir agente en la pestaña de review.
                                    KeyCode::Char('p') => {
                                        // Callarse cuando no hay ninguno es lo
                                        // mismo que estar roto, visto desde fuera.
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
                terminal.draw(|f| {
                    nav::draw(f, f.area(), Tab::Terminals);
                    terminals::draw_attached(
                        f, nav::panel_area(f.area()), &items, selected, sidebar_width, &status, screen, searching.as_deref(),
                    )
                })?;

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
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        match event {
                            // Con el buscador abierto las teclas son suyas.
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
                                items = terminals::fetch_terminals().await.unwrap_or_default();
                                if selected >= items.len() {
                                    selected = items.len().saturating_sub(1);
                                }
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
                            // Mirar lo que ya salió, como en el escritorio y
                            // el móvil. No se le manda al programa: es la vista
                            // de este panel la que se mueve.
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
                            // Sin un programa que pida el ratón, la rueda es
                            // lo mismo que ⇧RePág: mirar lo que ya salió. El
                            // scrollback cuenta al revés, hacia atrás.
                            Event::Mouse(mouse) if rail::is_wheel(mouse) && !screen.wants_mouse() => {
                                let (burst, _) = rail::drain_wheel(&mut events, mouse).await;
                                screen.scroll_back(-i32::from(burst * rail::LINES_PER_EVENT));
                            }
                            // The rail is still on screen while attached, so
                            // it still folds, resizes and — clicking another
                            // row — switches to that terminal.
                            // Un clic en el raíl hace lo mismo aquí que
                            // conectado: elegir fila abre esa terminal, el
                            // botón abre una nueva y entra en ella.
                            Event::Mouse(mouse) => {
                                // El área se calcula antes: el raíl toma
                                // prestado el ancho mientras dura el clic.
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
                    Some(event) = session.events_rx.recv() => match event {
                        terminals::SessionEvent::Output(bytes) => screen.feed(&bytes),
                        // Applied in order: the output that follows was
                        // painted for this size.
                        terminals::SessionEvent::Size(rows, cols) => {
                            session.shared = Some((rows, cols));
                            screen.resize(rows, cols);
                        }
                    },
                    _ = &mut session.exit_rx => {
                        mode = Mode::List;
                        items = terminals::fetch_terminals().await.unwrap_or_default();
                        if selected >= items.len() {
                            selected = items.len().saturating_sub(1);
                        }
                    }
                }
            }
            Mode::Review => {
                // Releer sola cuando toca, sin esperar a una tecla: mientras
                // trabajas en la rama, los ficheros cambian solos.
                if review.due_for_refresh() {
                    review.request_refresh();
                }
                terminal.draw(|f| {
                    nav::draw(f, f.area(), Tab::Review);
                    review::draw(f, nav::panel_area(f.area()), &review, sidebar_width, resizing)
                })?;
                tokio::select! {
                    maybe_event = events.next() => {
                        let Some(Ok(event)) = maybe_event else { continue };
                        let event = match nav::route(event, terminal.size()?.width) {
                            Routed::Panel(event) => event,
                            Routed::Switch(tab) => { mode = enter(tab, &mut review, &cwd, &mut shelf, std::mem::replace(&mut mode, Mode::List)).await; continue }
                            Routed::Ignored => continue,
                        };
                        // Todo el ratón de la review en un sitio: el raíl es
                        // el mismo componente aquí, así que plegar y arrastrar
                        // no pueden depender de qué panel estés mirando.
                        // La ráfaga de la rueda, sumada antes de repintar.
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
                            continue;
                        }
                        // El mismo modo tamaño que en la lista: aquí hay dos
                        // bordes que mover, el del raíl y el del informe. Con un
                        // cuadro de texto abierto no, que ahí una "s" es una "s".
                        let typing = review.is_typing();
                        if let Event::Key(key) = event {
                          // Salir, antes que nada: en modo crudo Ctrl+C no
                          // manda ninguna señal, y aquí no había ninguna otra
                          // tecla que cerrara la aplicación.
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
                    // Un latido mientras el auto está encendido: sin él, el
                    // bucle duerme hasta la siguiente tecla y no relee nunca.
                    _ = tokio::time::sleep(std::time::Duration::from_millis(500)), if review.auto_refresh() => {}
                    Some(update) = review.next_update() => match update {
                        review::ReviewUpdate::Stream(event) => review.handle_stream_event(event),
                        review::ReviewUpdate::Work(fetched) => review.apply_fetched(fetched),
                    },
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
