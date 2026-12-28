//! The task's terminals listed down the left of the dock, as the app's dock
//! does ("AGENTES"): each with its dot, name and folder, the one shown
//! highlighted, and "+ Nuevo agente" at the bottom. Which terminals are the
//! task's is the core's rule (`bento_core::belongs`).

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::i18n::t;

/// The list's width, its separator included.
pub(super) const LIST_WIDTH: u16 = 20;
/// Narrower than this inside, the dock has no room for the list: the
/// terminal takes it all and the title counts them instead.
pub(super) const ROOM_FOR_LIST: u16 = 50;
/// Rows per terminal in the list: its name, then its folder.
const ROWS_PER_ENTRY: u16 = 2;

const DIM: Style = Style::new().fg(Color::DarkGray);
const RUNNING: Style = Style::new().fg(Color::Green);
const PICKED: Style = Style::new().bg(Color::Indexed(236)).add_modifier(Modifier::BOLD);

/// One of the task's terminals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DockEntry {
    pub(super) id: String,
    pub(super) name: String,
    /// Where it is now, as the app shows it (`~/…`).
    pub(super) place: String,
    /// An agent runs in it: its dot is lit.
    pub(super) runs_agent: bool,
}

/// What a click on the list hit.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum DockHit {
    Terminal(usize),
    New,
}

/// The task's terminals in `terminals.list`, in its order; folders under
/// `home` shown as `~/…`.
pub(super) fn entries_of(list: &serde_json::Value, path: &str, home: &str) -> Vec<DockEntry> {
    let terminals = list.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut entries = Vec::new();
    for item in terminals {
        let scope = item.get("scope").and_then(serde_json::Value::as_str);
        if !bento_core::belongs(scope, Some(path)) {
            continue;
        }
        let Some(id) = item.get("pty_id").and_then(serde_json::Value::as_str) else { continue };
        let text = |key: &str| item.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
        let title = text("title");
        let name = if title.is_empty() { id.to_string() } else { title };
        let runs_agent = item.get("agent").is_some_and(|agent| !agent.is_null());
        entries.push(DockEntry { id: id.to_string(), name, place: short_place(&text("cwd"), home), runs_agent });
    }
    entries
}

/// A folder as the app shows it: the home folder as `~`.
pub(super) fn short_place(cwd: &str, home: &str) -> String {
    let is_under_home = !home.is_empty() && cwd.starts_with(home);
    if is_under_home {
        return format!("~{}", &cwd[home.len()..]);
    }
    cwd.to_string()
}

/// Whether the dock's inside of `inner_width` columns has room for the list.
pub(super) fn has_room(inner_width: u16) -> bool {
    inner_width >= ROOM_FOR_LIST
}

/// `text` cut to `width` columns, with an ellipsis when cut.
fn fitted(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// Draws the list in `area` (the dock's inside, left part).
pub(super) fn draw(frame: &mut ratatui::Frame, area: Rect, entries: &[DockEntry], shown: usize) {
    let width = usize::from(area.width.saturating_sub(2));
    let mut lines = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let is_shown = index == shown;
        let dot = if entry.runs_agent { RUNNING } else { DIM };
        let name_style = if is_shown { PICKED } else { Style::new() };
        let place_style = if is_shown { PICKED.fg(Color::DarkGray) } else { DIM };
        lines.push(Line::from(vec![Span::styled("● ", dot), Span::styled(fitted(&entry.name, width), name_style)]));
        lines.push(Line::from(vec![Span::raw("  "), Span::styled(fitted(&entry.place, width), place_style)]));
    }
    let list_height = area.height.saturating_sub(1);
    frame.render_widget(Paragraph::new(lines), Rect { height: list_height, ..area });
    let new_row = Rect { y: area.y + list_height, height: 1, ..area };
    frame.render_widget(Paragraph::new(Line::styled(fitted(&format!("+ {}", t("Nuevo agente")), width + 2), Style::new().fg(Color::Indexed(4)))), new_row);
}

/// What a click at (`column`, `row`), inside `area` coordinates, hit.
pub(super) fn hit(area: Rect, count: usize, column: u16, row: u16) -> Option<DockHit> {
    let is_in_list = column >= area.x && column < area.x + area.width && row >= area.y && row < area.y + area.height;
    if !is_in_list {
        return None;
    }
    let new_row = area.y + area.height.saturating_sub(1);
    if row == new_row {
        return Some(DockHit::New);
    }
    let index = usize::from((row - area.y) / ROWS_PER_ENTRY);
    (index < count).then_some(DockHit::Terminal(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> serde_json::Value {
        serde_json::json!([
            { "pty_id": "pty-a", "title": "Agent 5", "cwd": "/home/me/deitu", "agent": "claude", "scope": "task:/r/t" },
            { "pty_id": "pty-b", "title": "", "cwd": "/srv", "agent": null, "scope": "task:/r/t" },
            { "pty_id": "pty-c", "title": "Other", "scope": "task:/r/other" },
        ])
    }

    #[test]
    fn a_task_s_terminals_come_with_name_place_and_whether_an_agent_runs() {
        let entries = entries_of(&list(), "/r/t", "/home/me");
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[0].name.as_str(), entries[0].place.as_str(), entries[0].runs_agent), ("Agent 5", "~/deitu", true));
        assert_eq!((entries[1].name.as_str(), entries[1].runs_agent), ("pty-b", false), "no title: its id");
    }

    #[test]
    fn the_home_folder_is_shown_as_a_tilde() {
        assert_eq!(short_place("/home/me/x", "/home/me"), "~/x");
        assert_eq!(short_place("/srv/x", "/home/me"), "/srv/x");
    }

    #[test]
    fn a_click_picks_the_terminal_under_it_or_opens_a_new_one_at_the_bottom() {
        let area = Rect { x: 1, y: 1, width: 18, height: 20 };
        assert_eq!(hit(area, 2, 3, 1), Some(DockHit::Terminal(0)));
        assert_eq!(hit(area, 2, 3, 2), Some(DockHit::Terminal(0)), "its folder's row is it too");
        assert_eq!(hit(area, 2, 3, 3), Some(DockHit::Terminal(1)));
        assert_eq!(hit(area, 2, 3, 7), None, "below the last one");
        assert_eq!(hit(area, 2, 3, 20), Some(DockHit::New));
        assert_eq!(hit(area, 2, 30, 1), None, "on the terminal, not the list");
    }

    #[test]
    fn a_dock_too_narrow_has_no_list() {
        assert!(!has_room(ROOM_FOR_LIST - 1));
        assert!(has_room(ROOM_FOR_LIST));
    }
}
