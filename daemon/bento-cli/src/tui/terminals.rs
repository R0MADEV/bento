//! Terminals/agents list — the panel's landing view — with inline attach
//! (returns here when the remote session ends).

use crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use serde_json::{json, Value};

use super::pane::{self, Pane};
pub(super) use super::terminal_session::{Preview, Session};
pub(super) use super::terminal_keys::{is_detach_key, is_new_agent_key, is_search_key, scrollback_keys};
use super::sidebar::{ItemStatus, Sidebar, SidebarItem};
use crate::i18n::{t, tf};

#[derive(Clone, Default)]
pub(super) struct TerminalInfo {
    pub(super) pty_id: String,
    title: String,
    pub(super) cwd: String,
    /// Branch of the folder its agent runs in; none for a plain shell.
    branch: Option<String>,
    /// Working, waiting or idle, and why it calls for the user, as the core
    /// works it out for every client (`bento_core::activity`).
    activity: String,
    /// How loud its row is (`bento_core::activity::tone`).
    tone: String,
}

/// Which profile to open the next one with, cycling through the list: first
/// none (the daemon's shell), then each saved profile. It's the same gesture
/// as picking an agent in the review tab, and avoids a modal to choose
/// between three things.
pub(super) fn next_profile(profiles: usize, current: Option<usize>) -> Option<usize> {
    match current {
        None if profiles > 0 => Some(0),
        None => None,
        Some(index) if index + 1 < profiles => Some(index + 1),
        Some(_) => None,
    }
}

/// Where to open the new one: where the selected one is, and if there is
/// none, where the CLI was launched. The phone asks for the project; here the list
/// is already showing it, so asking again would be redundant.
pub(super) fn cwd_for_new(items: &[TerminalInfo], selected: usize, fallback: &str) -> String {
    items
        .get(selected)
        .map(|item| item.cwd.clone())
        .filter(|cwd| !cwd.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

pub(super) fn draw_list(frame: &mut ratatui::Frame, area: Rect, items: &[TerminalInfo], selected: usize, sidebar_width: u16, status: &str, list: ListState) {
    draw_chrome(frame, area, items, selected, sidebar_width, status, None, list);
}

/// Everything around the right column's contents: the rail, the status line
/// and the empty framed box. Shared so the layout cannot drift between the
/// list and the attached view — the rail must not shift when connecting.
/// What the list needs to know from the panel: which profile it would open the
/// next one with and whether the arrows are moving edges instead of the selection.
pub(super) struct ListState<'a> {
    pub(super) profile: Option<&'a str>,
    pub(super) resizing: bool,
    /// The name being typed, while one is being renamed.
    pub(super) renaming: Option<&'a str>,
    /// The selected terminal, live, to show instead of the "Enter to connect" card.
    pub(super) preview: Option<&'a super::screen::Screen>,
}

/// What the header needs to know about the attached terminal. Outside it none
/// of this means anything, hence they go together and in an `Option`.
struct Attachment<'a> {
    looking_back: bool,
    searching: Option<&'a str>,
}

#[allow(clippy::too_many_arguments)]
fn draw_chrome(frame: &mut ratatui::Frame, area: Rect, items: &[TerminalInfo], selected: usize, sidebar_width: u16, status: &str, attached: Option<Attachment>, list: ListState) {
    // The status line only takes room when it has something to say, so a
    // working panel is not permanently one row shorter for nothing.
    let status_height = u16::from(!status.is_empty());
    let body = Layout::vertical([Constraint::Min(1), Constraint::Length(status_height)]).split(area);
    if status_height > 0 {
        let line = Line::from(Span::styled(status, Style::new().fg(Color::Red)));
        frame.render_widget(Paragraph::new(line), body[1]);
    }
    let cols = Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(1)]).split(body[0]);
    // Each row carries its number: `1`…`9` jumps straight there, which is faster than
    // going down with the arrows when you have eight terminals open.
    let mut rows: Vec<SidebarItem> = Vec::new();
    for (index, t) in items.iter().enumerate() {
        let label = match index < 9 {
            true => format!("{} {}", index + 1, t.title),
            false => t.title.clone(),
        };
        rows.push(SidebarItem {
            label,
            detail: location(&t.cwd, t.branch.as_deref(), sidebar_width),
            status: if t.activity == "working" { ItemStatus::Active } else { ItemStatus::Idle },
            badges: activity_badges(&t.tone),
        });
    }
    Sidebar {
        action: Some(&match list.profile {
            Some(name) => tf("n nuevo · d cerrar · {name}", &[("name", &name)]),
            None => t("n nuevo · d cerrar · p perfil").to_string(),
        }),
        empty_message: t("No hay terminales"),
        ..Sidebar::new("TERMINAL", &rows, selected)
    }
    .render(frame, cols[0]);

    if let Some(attached) = attached {
        Pane {
            title: items.get(selected).map(|t| t.title.as_str()).unwrap_or(""),
            // While looking back what's arriving isn't visible, and without saying so that
            // looks like a hung terminal.
            hint: &match (attached.searching, attached.looking_back) {
                (Some(term), _) => tf("buscar: {term}▏ (Enter siguiente · Esc salir)", &[("term", &term)]),
                (None, true) => t("mirando atrás · ⇧AvPág para volver al final").to_string(),
                (None, false) => t("F5 nuevo · F12 lista · ⇧RePág atrás · F3 buscar").to_string(),
            },
            focused: true,
        }
        .render(frame, cols[1]);
        return;
    }
    draw_detail(frame, items.get(selected), cols[1], &list);
}

/// Where the remote terminal is painted: the right column, minus the border
/// its block draws. The caller needs this before rendering, to tell the pty
/// what size to wrap its output to.
pub(super) fn terminal_area(frame: Rect, sidebar_width: u16, status: &str) -> Rect {
    let status_height = u16::from(!status.is_empty());
    let body = Layout::vertical([Constraint::Min(1), Constraint::Length(status_height)]).split(frame);
    let cols = Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(1)]).split(body[0]);
    // The pane's own frame is not usable space; handing the pty the outer
    // size would make it wrap one column late and one row short.
    pane::inner(cols[1])
}

/// The panel while a terminal is attached: the rail stays put on the left and
/// the emulated screen is drawn into the right column.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_attached(frame: &mut ratatui::Frame, area: Rect, items: &[TerminalInfo], selected: usize, sidebar_width: u16, status: &str, screen: &super::screen::Screen, searching: Option<&str>) {
    let attachment = Attachment { looking_back: screen.is_scrolled_back(), searching };
    draw_chrome(frame, area, items, selected, sidebar_width, status, Some(attachment), ListState { profile: None, resizing: false, renaming: None, preview: None });
    let area = terminal_area(area, sidebar_width, status);
    screen.render(frame, area);
    if let Some((x, y)) = screen.cursor_in(area) {
        frame.set_cursor_position((x, y));
    }
}

/// Opens a terminal in `cwd` and returns its pty id, so the caller can select
/// the row that is about to appear instead of guessing where it landed.
pub(super) async fn open_terminal(cwd: &str, shell: Option<&str>) -> std::io::Result<String> {
    let mut body = json!({ "id": "1", "cmd": "terminal.open", "cwd": cwd });
    if let Some(shell) = shell {
        body["shell"] = json!(shell);
    }
    let data = crate::request_data(body).await?;
    Ok(data.get("pty_id").and_then(Value::as_str).unwrap_or_default().to_string())
}

/// The right column while nothing is attached: what Enter would connect to,
/// and the keys that work here.
fn draw_detail(frame: &mut ratatui::Frame, current: Option<&TerminalInfo>, area: Rect, list: &ListState) {
    let dim = Style::new().fg(Color::DarkGray);
    let body = match current {
        Some(t) => vec![
            Line::from(Span::styled(t.title.as_str(), Style::new().fg(Color::White))),
            Line::from(Span::styled(t.cwd.as_str(), dim)),
            Line::raw(""),
            Line::from(Span::styled(crate::i18n::t("Enter para conectar"), dim)),
        ],
        None => vec![Line::from(Span::styled(t("Abrí un terminal desde Bento."), dim))],
    };
    let inner = Pane {
        title: match (list.preview, current) {
            (Some(_), Some(terminal)) => terminal.title.as_str(),
            _ => "",
        },
        // In size mode it says so, because the arrows stop moving the
        // selection: pressing `s` and seeing nothing is as good as not pressing.
        hint: &match (list.renaming, list.resizing) {
            (Some(name), _) => tf("nombre: {name}▏ (Enter guardar · Esc cancelar)", &[("name", &name)]),
            (None, true) => t("MODO TAMAÑO · ←/→ ancho del raíl · s o Esc salir").to_string(),
            // Looking does not resize the terminal under whoever is using it,
            // so one bigger than this panel is seen only in part.
            (None, false) if list.preview.is_some_and(|screen| is_cropped(screen.size(), area)) =>
                t("vista recortada (está abierto más grande en otro lado) · Enter para ajustarlo a este panel y usarlo").to_string(),
            (None, false) => t("1-9/↑↓ elegir · Enter conectar · n nuevo · r renombrar · d cerrar · p perfil · s tamaño · Tab review · q salir").to_string(),
        },
        focused: false,
    }
    .render(frame, area);
    match list.preview {
        Some(screen) => screen.render(frame, inner),
        None => frame.render_widget(Paragraph::new(body), inner),
    }
}

/// Why the terminal calls for the user, worded by its tone: it rang, or went
/// quiet mid-work.
fn activity_badges(tone: &str) -> Vec<Span<'static>> {
    match tone {
        "calling" => vec![super::tasks::chip(t("te llama").into(), super::tasks::RED_CHIP)],
        "waiting" => vec![super::tasks::chip(t("esperándote").into(), super::tasks::ORANGE_CHIP)],
        _ => Vec::new(),
    }
}

/// Where a terminal's agent is working: its folder and, in a repository, the
/// branch — the same line the app and the phone show. The folder gives way to
/// the branch when the rail is too narrow for both.
fn location(cwd: &str, branch: Option<&str>, sidebar_width: u16) -> String {
    let Some(branch) = branch else { return short_cwd(cwd, sidebar_width) };
    let branch_width = branch.chars().count() as u16 + 3;
    format!("{} · {branch}", short_cwd(cwd, sidebar_width.saturating_sub(branch_width)))
}

/// Whether a mouse event belongs to the program in the terminal rather than
/// to the panel: it asked for the mouse and the pointer is on its screen. The
/// rail stays the panel's, or no other terminal could be chosen with a click
/// while an agent that tracks the mouse is open; nor is a held rail edge's.
pub(super) fn is_for_program((wants_mouse, rail_held): (bool, bool), mouse: crossterm::event::MouseEvent, terminal: Rect) -> bool {
    wants_mouse && !rail_held && terminal.contains(ratatui::layout::Position::new(mouse.column, mouse.row))
}

/// Whether a terminal of `size` (rows, cols) is too big to be seen whole in
/// the pane drawn at `area`, borders included.
fn is_cropped(size: (u16, u16), area: Rect) -> bool {
    let (rows, cols) = size;
    rows > area.height.saturating_sub(2) || cols > area.width.saturating_sub(2)
}

/// `~` for home and a leading ellipsis for anything long: the rail is narrow,
/// so a full path would be cut mid-segment and read as nothing.
fn short_cwd(cwd: &str, sidebar_width: u16) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let shortened = match cwd.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => cwd.to_string(),
    };
    let budget = sidebar_width.saturating_sub(4).max(1) as usize;
    if shortened.chars().count() <= budget {
        return shortened;
    }
    let tail: String = shortened.chars().skip(shortened.chars().count() - (budget - 1)).collect();
    format!("…{tail}")
}

/// A click on the rail, attached or not: picking a row opens that
/// terminal and the button opens a new one and enters it. It was written twice,
/// once per mode, and both did the same.
///
/// Returns the mode to go to, or the notice of why it couldn't.
pub(super) async fn rail_click(
    rail: super::rail::RailMouse<'_>,
    mouse: crossterm::event::MouseEvent,
    items: &mut Vec<TerminalInfo>,
    selected: &mut usize,
    area: ratatui::layout::Rect,
    open: (&str, Option<&str>),
) -> Option<Result<super::Mode, String>> {
    let (cwd, shell) = open;
    let index = match rail.handle(mouse)? {
        super::rail::RailClick::Select(index) => index,
        super::rail::RailClick::Group(_) => return None,
        super::rail::RailClick::Action => {
            let where_to = cwd_for_new(items, *selected, cwd);
            match new_agent(&where_to, shell).await {
                Ok((fetched, index)) => {
                    *items = fetched;
                    index?
                }
                Err(message) => return Some(Err(message)),
            }
        }
    };
    *selected = index;
    let item = items.get(index)?;
    Some(attach_to(&item.pty_id, area).await)
}

/// What a key does to the name being typed: keep
/// typing it, save it or drop it.
pub(super) enum Rename {
    Typing(String),
    Save(String),
    Cancel,
}

pub(super) fn rename_key(name: String, code: KeyCode) -> Rename {
    let mut name = name;
    match code {
        KeyCode::Esc => Rename::Cancel,
        KeyCode::Enter => Rename::Save(name),
        KeyCode::Backspace => { name.pop(); Rename::Typing(name) }
        KeyCode::Char(c) => { name.push(c); Rename::Typing(name) }
        _ => Rename::Typing(name),
    }
}

/// Names a terminal. The daemon already knew how —the desktop
/// uses it— and from here there was no way to ask for it.
pub(super) async fn rename_terminal(pty_id: &str, title: &str) -> std::io::Result<()> {
    crate::request_data(json!({
        "id": "1", "cmd": "terminal.set_title", "pty_id": pty_id, "title": title,
    })).await?;
    Ok(())
}

/// Closes a terminal. The same the desktop and the phone do: all three
/// talk to the same daemon, and this was the only one of the three that could
/// only open them.
pub(super) async fn close_terminal(pty_id: &str) -> std::io::Result<()> {
    crate::request_data(json!({ "id": "1", "cmd": "terminal.close", "pty_id": pty_id })).await?;
    Ok(())
}

/// Where the cursor ends up after closing the one in row `selected`, counting the
/// terminals there were before. Closing the last one left the cursor pointing at
/// a row that no longer exists.
pub(super) fn selection_after_close(before: usize, selected: usize) -> usize {
    let left = before.saturating_sub(1);
    selected.min(left.saturating_sub(1))
}

pub(super) async fn fetch_terminals() -> std::io::Result<Vec<TerminalInfo>> {
    let data = crate::request_data(json!({ "id": "1", "cmd": "terminals.list" })).await?;
    let mut items = Vec::new();
    for v in data.as_array().map(Vec::as_slice).unwrap_or_default() {
        if !super::dock::is_general(v) {
            continue;
        }
        items.push(TerminalInfo {
            pty_id: v.get("pty_id").and_then(Value::as_str).unwrap_or_default().to_string(),
            title: v.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            cwd: v.get("cwd").and_then(Value::as_str).unwrap_or_default().to_string(),
            branch: v.get("branch").and_then(Value::as_str).map(str::to_string),
            activity: v.get("activity").and_then(Value::as_str).unwrap_or("idle").to_string(),
            tone: v.get("tone").and_then(Value::as_str).unwrap_or("quiet").to_string(),
        });
    }
    Ok(items)
}

/// row, and switching while already attached.
pub(super) async fn attach_to(pty_id: &str, area: ratatui::layout::Rect) -> Result<super::Mode, String> {
    match Session::connect(pty_id, area.height, area.width).await {
        Ok(session) => Ok(super::Mode::Attached(Box::new(super::Attached {
            session,
            screen: super::screen::Screen::new(area.height, area.width),
        }))),
        Err(error) => Err(tf("No se pudo conectar: {error}", &[("error", &error)])),
    }
}

/// The terminals read again, with the selection kept inside the list.
pub(super) async fn reload(items: &mut Vec<TerminalInfo>, selected: &mut usize) {
    listed(items, selected, fetch_terminals().await.unwrap_or_default());
}

/// The terminals as read, off the loop or not, with the selection kept
/// inside the list.
/// Gives the row at `selected` its new name, at once, and says which terminal
/// that is; none when there is no such row.
pub(super) fn retitle(items: &mut [TerminalInfo], selected: usize, title: &str) -> Option<String> {
    let item = items.get_mut(selected)?;
    item.title = title.to_string();
    Some(item.pty_id.clone())
}

pub(super) fn listed(items: &mut Vec<TerminalInfo>, selected: &mut usize, fetched: Vec<TerminalInfo>) {
    *items = fetched;
    *selected = (*selected).min(items.len().saturating_sub(1));
}

/// Opens a terminal and reports where it landed in the refreshed list, so the
/// caller can select it. Shared by the "n" key and the rail's action button.
pub(super) async fn new_agent(
    cwd: &str,
    shell: Option<&str>,
) -> Result<(Vec<TerminalInfo>, Option<usize>), String> {
    match open_terminal(cwd, shell).await {
        Ok(pty_id) => {
            let items = fetch_terminals().await.unwrap_or_default();
            let index = items.iter().position(|t| t.pty_id == pty_id);
            Ok((items, index))
        }
        Err(error) => Err(tf("No se pudo abrir: {error}", &[("error", &error)])),
    }
}

/// The marked row after moving the wheel, without leaving the list.
pub(crate) fn scrolled(selected: usize, rows: usize, step: i16) -> usize {
    let last = rows.saturating_sub(1);
    selected.saturating_add_signed(step as isize).min(last)
}

#[cfg(test)]
mod tests {
    /// What the core says of the terminal (`bento_core::activity`), worded on its row.
    #[test]
    fn a_terminal_calling_for_the_user_says_so_on_its_row() {
        let words = |tone: &str| super::activity_badges(tone).iter().map(|span| span.content.to_string()).collect::<String>();
        assert_eq!(words("calling"), " te llama ");
        assert_eq!(words("waiting"), " esperándote ");
        assert_eq!(words("working"), "", "the row's status already says it works");
        assert_eq!(words("quiet"), "");
    }

    /// Saving a name waited for the daemon to rename it and list everything
    /// again, with the panel frozen meanwhile: the row shows it at once now.
    #[test]
    fn a_renamed_row_shows_its_new_name_at_once() {
        let row = |id: &str| super::TerminalInfo { pty_id: id.into(), title: "zsh".into(), ..Default::default() };
        let mut items = vec![row("a"), row("b")];
        assert_eq!(super::retitle(&mut items, 1, "build"), Some("b".to_string()));
        assert_eq!(items[1].title, "build");
        assert_eq!(items[0].title, "zsh");
        assert_eq!(super::retitle(&mut items, 5, "nada"), None, "no row, nothing renamed");
    }

    #[test]
    fn the_wheel_stops_at_both_ends_of_the_list() {
        assert_eq!(super::scrolled(0, 2, 3), 1, "no se pasa del final");
        assert_eq!(super::scrolled(1, 2, -3), 0, "ni del principio");
        assert_eq!(super::scrolled(0, 0, 3), 0, "ni con la lista vacía");
        assert_eq!(super::scrolled(4, 9, 1), 5, "una muesca, una fila");
    }

    use super::*;
    use super::super::terminal_keys::{key_event_to_bytes, paste_bytes};
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn plain_char_encodes_as_utf8() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Char('a'), KeyModifiers::NONE)), b"a");
    }

    #[test]
    fn uppercase_char_is_not_treated_as_control() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Char('A'), KeyModifiers::SHIFT)), b"A");
    }

    #[test]
    fn enter_sends_carriage_return_not_newline() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Enter, KeyModifiers::NONE)), b"\r");
    }

    #[test]
    fn backspace_sends_del_not_bs() {
        // 0x08 would round-trip as Ctrl+H through crossterm's own parser.
        assert_eq!(key_event_to_bytes(press(KeyCode::Backspace, KeyModifiers::NONE)), vec![0x7f]);
    }

    #[test]
    fn arrow_keys_send_ansi_sequences() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Up, KeyModifiers::NONE)), b"\x1b[A");
        assert_eq!(key_event_to_bytes(press(KeyCode::Down, KeyModifiers::NONE)), b"\x1b[B");
        assert_eq!(key_event_to_bytes(press(KeyCode::Right, KeyModifiers::NONE)), b"\x1b[C");
        assert_eq!(key_event_to_bytes(press(KeyCode::Left, KeyModifiers::NONE)), b"\x1b[D");
    }

    #[test]
    fn ctrl_c_sends_0x03() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Char('c'), KeyModifiers::CONTROL)), vec![0x03]);
    }

    #[test]
    fn ctrl_a_sends_0x01() {
        assert_eq!(key_event_to_bytes(press(KeyCode::Char('a'), KeyModifiers::CONTROL)), vec![0x01]);
    }

    #[test]
    fn f12_is_the_way_back_to_the_list() {
        // Attached, every other key belongs to the remote program, so without
        // this the user is trapped until the remote terminal dies.
        assert!(is_detach_key(press(KeyCode::F(12), KeyModifiers::NONE)));
    }

    #[test]
    fn the_way_out_does_not_need_a_modifier_a_spanish_layout_cannot_type() {
        // Ctrl+] was unreachable here: on a Spanish layout "]" is AltGr+"+".
        // A bare function key is typable on every layout.
        assert!(is_detach_key(press(KeyCode::F(12), KeyModifiers::NONE)));
        assert!(!is_detach_key(press(KeyCode::Char(']'), KeyModifiers::NONE)));
    }

    #[test]
    fn f5_opens_a_new_agent_without_leaving_the_terminal() {
        assert!(is_new_agent_key(press(KeyCode::F(5), KeyModifiers::NONE)));
        assert!(!is_new_agent_key(press(KeyCode::F(4), KeyModifiers::NONE)));
    }

    #[test]
    fn reserving_f5_costs_the_remote_program_nothing() {
        // It was already unmapped, so nothing that used to reach the pty stops
        // doing so — unlike F1–F4, which do carry sequences.
        assert!(key_event_to_bytes(press(KeyCode::F(5), KeyModifiers::NONE)).is_empty());
        assert!(!key_event_to_bytes(press(KeyCode::F(4), KeyModifiers::NONE)).is_empty());
    }

    #[test]
    fn ordinary_keys_still_reach_the_remote_program() {
        assert!(!is_detach_key(press(KeyCode::Char('c'), KeyModifiers::CONTROL)));
        assert!(!is_detach_key(press(KeyCode::F(1), KeyModifiers::NONE)));
        assert!(!is_detach_key(press(KeyCode::Esc, KeyModifiers::NONE)));
    }

    #[test]
    fn a_detach_key_release_does_not_count_as_a_second_detach() {
        let mut key = press(KeyCode::F(12), KeyModifiers::NONE);
        key.kind = KeyEventKind::Release;
        assert!(!is_detach_key(key));
    }

    #[test]
    fn release_events_are_ignored() {
        let mut key = press(KeyCode::Char('a'), KeyModifiers::NONE);
        key.kind = KeyEventKind::Release;
        assert!(key_event_to_bytes(key).is_empty());
    }

    #[test]
    fn unmapped_key_returns_empty() {
        assert!(key_event_to_bytes(press(KeyCode::F(9), KeyModifiers::NONE)).is_empty());
    }

    /// Renders the whole list view and returns the screen as text, so a test
    /// can assert on what the user actually ends up seeing.
    fn render_list(items: &[TerminalInfo], status: &str) -> String {
        render_list_with(items, status, None)
    }

    fn render_list_with(items: &[TerminalInfo], status: &str, preview: Option<&super::super::screen::Screen>) -> String {
        let (width, height) = (70u16, 12u16);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw_list(frame, frame.area(), items, 0, 24, status, ListState { profile: None, resizing: false, renaming: None, preview })).unwrap();
        crate::tui::test_screen::lines(terminal.backend().buffer(), width, height).join("\n")
    }

    // Choosing a row shows that terminal live, as the app does: what was asked
    // in it from another client must be readable without connecting first.
    #[test]
    fn the_selected_terminal_is_shown_live_while_browsing_the_list() {
        let mut live = super::super::screen::Screen::new(8, 40);
        live.feed(b"pregunta hecha en la app");
        let items = [TerminalInfo { pty_id: "1".into(), title: "agente".into(), cwd: "/repo".into(), branch: None, ..Default::default() }];

        let screen = render_list_with(&items, "", Some(&live));

        assert!(screen.contains("pregunta hecha en la app"), "se tiene que ver lo que hay en el terminal:\n{screen}");
    }

    // Looking at a terminal does not resize it under whoever is using it, so a
    // bigger one is seen in part — and has to say so, or it just looks broken.
    #[test]
    fn a_preview_too_big_for_the_pane_says_it_is_cropped() {
        let live = super::super::screen::Screen::new(64, 224);
        let items = [TerminalInfo { pty_id: "1".into(), title: "agente".into(), cwd: "/repo".into(), branch: None, ..Default::default() }];

        let screen = render_list_with(&items, "", Some(&live));

        assert!(screen.contains("vista recortada"), "tiene que avisar de que no se ve entero:\n{screen}");
    }

    #[test]
    fn a_failure_is_shown_instead_of_swallowed() {
        // "n" failed silently whenever the daemon was down: the whole point of
        // the status line is that the user sees why nothing happened.
        let screen = render_list(&[], "No se pudo abrir: Connection refused");
        assert!(screen.contains("Connection refused"), "el fallo tiene que verse en pantalla");
    }

    #[test]
    fn with_nothing_to_report_no_status_line_is_painted() {
        assert!(!render_list(&[], "").contains("No se pudo"));
    }

    #[test]
    fn the_terminal_area_starts_after_the_rail_and_excludes_the_border() {
        let area = terminal_area(Rect::new(0, 0, 100, 30), 24, "");

        // Right column is x=24..100; the block's border eats one column and
        // one row on each side.
        assert_eq!(area, Rect::new(25, 1, 74, 28));
    }

    #[test]
    fn a_status_line_takes_a_row_from_the_terminal_not_from_thin_air() {
        let without = terminal_area(Rect::new(0, 0, 100, 30), 24, "");
        let with = terminal_area(Rect::new(0, 0, 100, 30), 24, "algo falló");

        assert_eq!(with.height, without.height - 1);
    }

    #[test]
    fn widening_the_rail_narrows_the_terminal_by_the_same_amount() {
        let narrow = terminal_area(Rect::new(0, 0, 100, 30), 24, "");
        let wide = terminal_area(Rect::new(0, 0, 100, 30), 34, "");

        assert_eq!(wide.width, narrow.width - 10);
    }

    #[test]
    fn a_short_path_is_left_alone() {
        assert_eq!(short_cwd("/tmp/bento", 24), "/tmp/bento");
    }

    #[test]
    fn a_long_path_keeps_its_tail_which_is_the_part_that_identifies_it() {
        let short = short_cwd("/opt/muy/larga/ruta/que/no/entra/en/la/barra/proyecto", 24);
        assert!(short.chars().count() <= 20);
        assert!(short.ends_with("proyecto"), "el final es lo que distingue una ruta de otra");
        assert!(short.starts_with('…'));
    }

    #[test]
    fn a_wider_rail_shortens_less() {
        let path = "/opt/muy/larga/ruta/que/no/entra/en/la/barra/proyecto";
        assert!(short_cwd(path, 40).chars().count() > short_cwd(path, 24).chars().count());
    }

    // An agent that asked for the mouse gets the clicks on its own screen, not
    // the ones on the rail: those still choose another terminal.
    #[test]
    fn a_click_on_the_rail_is_not_handed_to_the_program_that_wants_the_mouse() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let click = |column, row| MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE };
        let terminal = Rect::new(30, 1, 50, 20);

        assert!(is_for_program((true, false), click(40, 5), terminal));
        assert!(!is_for_program((true, false), click(5, 5), terminal));
        assert!(!is_for_program((false, false), click(40, 5), terminal));
    }

    // A paste reaches the program as one: inside the brackets it asked for,
    // so a shell or an agent takes it as text and not as typed commands.
    #[test]
    fn a_paste_goes_to_the_program_whole() {
        assert_eq!(paste_bytes("ls\nrm x", true), b"\x1b[200~ls\rrm x\x1b[201~".to_vec());
        assert_eq!(paste_bytes("ls\nrm x", false), b"ls\rrm x".to_vec());
        assert_eq!(paste_bytes("a\x1b[201~b", true), b"\x1b[200~ab\x1b[201~".to_vec(), "it cannot close the brackets itself");
    }

    // Dragged fast, the rail's edge is behind the pointer: the moves that land
    // on the terminal are still the rail's, not the program's.
    #[test]
    fn a_drag_of_the_rail_s_edge_is_not_handed_to_the_program() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let drag = MouseEvent { kind: MouseEventKind::Drag(MouseButton::Left), column: 40, row: 5, modifiers: KeyModifiers::NONE };
        assert!(!is_for_program((true, true), drag, Rect::new(30, 1, 50, 20)));
    }

    #[test]
    fn a_terminal_bigger_than_the_pane_is_reported_as_cropped() {
        let pane = Rect::new(0, 0, 100, 30);
        assert!(is_cropped((64, 224), pane));
        assert!(is_cropped((28, 120), pane));
        assert!(!is_cropped((28, 98), pane));
    }

    #[test]
    fn an_agent_shows_its_folder_and_branch() {
        assert_eq!(location("/tmp/bento", Some("main"), 40), "/tmp/bento · main");
        assert_eq!(location("/tmp/bento", None, 40), "/tmp/bento");
    }

    #[test]
    fn a_long_branch_shortens_the_folder_instead_of_running_off_the_rail() {
        let shown = location("/opt/una/ruta/bastante/larga/proyecto", Some("feat/login"), 30);
        assert!(shown.ends_with(" · feat/login"));
        assert!(shown.starts_with('…'));
    }

    #[test]
    fn an_empty_cwd_stays_empty_rather_than_becoming_a_lone_tilde() {
        assert_eq!(short_cwd("", 24), "");
    }

    #[test]
    fn an_absurdly_narrow_rail_does_not_underflow_the_budget() {
        assert!(!short_cwd("/tmp/bento", 2).is_empty());
    }

    #[test]
    fn closing_the_last_terminal_leaves_the_selection_inside_the_list() {
        // Killing the last one left the cursor pointing at a row that's no
        // longer there, and the next key read outside the list.
        assert_eq!(selection_after_close(3, 2), 1);
        assert_eq!(selection_after_close(3, 0), 0);
        assert_eq!(selection_after_close(1, 0), 0, "sin terminales, la primera fila");
    }

    #[test]
    fn shift_pageup_looks_back_and_plain_pageup_belongs_to_the_program() {
        assert_eq!(scrollback_keys(press(KeyCode::PageUp, KeyModifiers::SHIFT)), Some(10));
        assert_eq!(scrollback_keys(press(KeyCode::PageDown, KeyModifiers::SHIFT)), Some(-10));
        // Without Shift they belong to the program inside: `less` and `htop` want them.
        assert_eq!(scrollback_keys(press(KeyCode::PageUp, KeyModifiers::NONE)), None);
        assert_eq!(scrollback_keys(press(KeyCode::Char('a'), KeyModifiers::SHIFT)), None);
    }

    #[test]
    fn f3_is_the_search_key_and_letters_belong_to_the_program() {
        assert!(is_search_key(press(KeyCode::F(3), KeyModifiers::NONE)));
        assert!(!is_search_key(press(KeyCode::Char('/'), KeyModifiers::NONE)));
    }

    fn info(cwd: &str) -> TerminalInfo {
        TerminalInfo { pty_id: "1".into(), title: "t".into(), cwd: cwd.into(), branch: None, ..Default::default() }
    }

    #[test]
    fn a_new_terminal_opens_where_the_selected_one_lives() {
        let items = vec![info("/repo/uno"), info("/repo/dos")];

        assert_eq!(cwd_for_new(&items, 1, "/donde-sea"), "/repo/dos");
    }

    #[test]
    fn with_no_terminals_it_falls_back_to_where_the_cli_started() {
        assert_eq!(cwd_for_new(&[], 0, "/donde-sea"), "/donde-sea");
        assert_eq!(cwd_for_new(&[info("")], 0, "/donde-sea"), "/donde-sea");
    }

    #[test]
    fn the_profile_cycles_through_the_saved_ones_and_back_to_none() {
        assert_eq!(next_profile(2, None), Some(0));
        assert_eq!(next_profile(2, Some(0)), Some(1));
        assert_eq!(next_profile(2, Some(1)), None, "y vuelve al shell de siempre");
    }

    #[test]
    fn with_no_profiles_there_is_nothing_to_cycle() {
        assert_eq!(next_profile(0, None), None);
    }

    #[test]
    fn typing_a_name_and_saving_it() {
        let name = match rename_key(String::new(), KeyCode::Char('a')) {
            Rename::Typing(name) => name,
            _ => panic!("escribir no guarda ni cancela"),
        };
        assert_eq!(name, "a");
        assert!(matches!(rename_key(name.clone(), KeyCode::Enter), Rename::Save(saved) if saved == "a"));
        assert!(matches!(rename_key(name, KeyCode::Esc), Rename::Cancel));
    }

    #[test]
    fn backspace_erases_instead_of_cancelling() {
        // Deleting one letter can't drop the whole name.
        assert!(matches!(rename_key("ab".into(), KeyCode::Backspace), Rename::Typing(name) if name == "a"));
    }
}
