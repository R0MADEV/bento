//! The Jira board in the pane, worked as the app's: the arrows walk its
//! cards, Enter (or a click) opens one over it and Esc goes back, Shift with
//! ← → carries a card to the next lane as dragging it does there, and the
//! wheel walks a lane. Apart from `panels.rs` to keep it in budget.

use bento_jira::client::LaneTarget;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::text::Line;

use super::jira_state::{Focus, JiraState};
use super::Panel;
use crate::i18n::{n_, t};
use crate::tui::browse;
use crate::tui::listing::jira_board;

/// What the pane says before there is an account to read with.
const NO_ACCOUNT: [&str; 4] = [
    n_("Aún no hay ninguna cuenta de Jira."),
    "",
    n_("a añade una: el sitio (https://empresa.atlassian.net), tu email y un API"),
    n_("token (id.atlassian.com → Security → API tokens). Se comparte con el escritorio."),
];

impl Panel {
    /// A key of the Jira tab. True when it was one.
    pub(super) async fn jira_key(&mut self, key: KeyEvent) -> bool {
        if self.jira.is_none() {
            return false;
        }
        if self.jira_ask_key(key.code) || self.jira_picker_key(key.code) {
            return true;
        }
        let Some(jira) = &mut self.jira else { return false };
        let is_shifted = key.modifiers.contains(KeyModifiers::SHIFT);
        match (jira.focus, key.code) {
            (Focus::Accounts, KeyCode::Right | KeyCode::Enter) if jira.active().is_some() => jira.focus = Focus::Board,
            (Focus::Board, KeyCode::Left) if is_shifted => self.jira_carry(-1),
            (Focus::Board, KeyCode::Right) if is_shifted => self.jira_carry(1),
            (Focus::Board, KeyCode::Left) if jira.cursor.0 == 0 => jira.focus = Focus::Accounts,
            (Focus::Board, KeyCode::Esc) => jira.focus = Focus::Accounts,
            (Focus::Board, KeyCode::Left) => jira.move_cursor(-1, 0),
            (Focus::Board, KeyCode::Right) => jira.move_cursor(1, 0),
            (Focus::Board, KeyCode::Up) => jira.move_cursor(0, -1),
            (Focus::Board, KeyCode::Down) => jira.move_cursor(0, 1),
            (Focus::Board, KeyCode::Enter) => self.jira_open_issue(),
            (Focus::Issue, KeyCode::Esc | KeyCode::Left) => {
                jira.focus = Focus::Board;
                jira.viewing = None;
            }
            (Focus::Issue, KeyCode::Up) => self.browser.scroll_by(-1),
            (Focus::Issue, KeyCode::Down) => {
                self.browser.scroll_by(1);
                self.clamp_scroll();
            }
            _ => return self.jira_action(key.code),
        }
        true
    }

    /// Carries the picked card `by` lanes over, by the transition that leads
    /// there (`bento_jira`'s rule), as dropping it on that lane in the app.
    fn jira_carry(&mut self, by: isize) {
        let Some(jira) = &mut self.jira else { return };
        let Some(issue) = jira.picked() else { return };
        let lanes = jira.lanes();
        let Some(lane) = jira.cursor.0.checked_add_signed(by).and_then(|index| lanes.get(index)) else { return };
        let target = LaneTarget { name: lane.name.clone(), category: lane.category };
        let word = format!("✓ {} → {}", issue.key, crate::tui::listing::jira::lane_name(lane));
        let columns = jira.columns.clone();
        jira.follow = Some(issue.key.clone());
        jira.run(true, move |client| async move { client.move_to_lane(&issue.key, &target, &columns).await.map(|()| word) });
    }

    /// The pane on the Jira tab: a picker, the board under its header, or
    /// None when an issue is open over it (the detail, scrolled as any).
    pub(super) fn jira_pane(&self, width: u16, height: u16) -> Option<Vec<Line<'static>>> {
        let jira = self.jira.as_ref()?;
        if let Some(lines) = self.jira_picker_lines() {
            return Some(lines);
        }
        if jira.active().is_none() {
            return Some(NO_ACCOUNT.iter().map(|line| Line::raw(t(line))).collect());
        }
        if jira.focus == Focus::Issue {
            return None;
        }
        let mut lines = jira.pane_header();
        let lanes = jira.lanes();
        let is_empty = lanes.iter().all(|lane| lane.issues.is_empty());
        if is_empty {
            let word = if jira.loading { t("Cargando…") } else { t("No hay issues aquí") };
            lines.push(Line::raw(word));
            return Some(lines);
        }
        let titles = JiraState::lane_titles(&lanes);
        let board_height = height.saturating_sub(lines.len() as u16);
        let painted = jira_board::board(&lanes, &titles, jira.cursor, width, board_height);
        jira.cards.replace(painted.cards);
        lines.extend(painted.lines);
        Some(lines)
    }

    /// The board is in the pane, with its own scrolling: no bars.
    pub(super) fn jira_board_shown(&self) -> bool {
        self.jira.as_ref().is_some_and(|jira| jira.focus != Focus::Issue || jira.picker.is_some())
    }

    /// The pane's title: the card opened, or where the board comes from.
    pub(super) fn jira_title(&self) -> Option<String> {
        let jira = self.jira.as_ref()?;
        if jira.focus == Focus::Issue {
            return jira.shown().map(|issue| format!("{} {}", issue.key, issue.summary));
        }
        Some(jira.active().map(|account| account.id.clone()).unwrap_or_default())
    }

    /// The pane has the keys rather than the rail.
    pub(super) fn jira_pane_focused(&self) -> bool {
        self.jira.as_ref().is_some_and(|jira| jira.focus != Focus::Accounts)
    }

    /// A click on a card picks it and opens it. True when it was on one.
    pub(super) fn jira_click(&mut self, mouse: MouseEvent, sidebar_width: u16) -> bool {
        let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let on_board = self.jira_board_shown() && browse::on_detail(mouse.column, sidebar_width);
        if !(is_click && on_board) {
            return false;
        }
        let Some(jira) = &mut self.jira else { return false };
        // The pane's border, then the lines over the board.
        let top = 1 + jira.pane_header().len() as u16;
        let column = mouse.column.saturating_sub(sidebar_width + 1);
        let found = mouse.row.checked_sub(top).and_then(|row| jira_board::card_at(&jira.cards.borrow(), column, row));
        let Some(cursor) = found else { return false };
        jira.cursor = cursor;
        self.jira_open_issue();
        true
    }

    /// The wheel over the board walks the lane. True when it did.
    pub(super) fn jira_wheel(&mut self, step: i16) -> bool {
        if !self.jira_board_shown() {
            return false;
        }
        let Some(jira) = &mut self.jira else { return false };
        jira.focus = Focus::Board;
        jira.move_cursor(0, isize::from(step.signum()));
        true
    }
}
