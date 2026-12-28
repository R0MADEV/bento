//! A review done in a terminal, shown as the desktop shows it: its report on
//! top of the right column, foldable, and under it the agent's terminal, the
//! same dock as a task's (`tui::dock`), gone into with `t` and left with F12.

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};
use serde_json::json;

use super::ReviewState;
use crate::i18n::t;

/// The report's share of the column, in tenths, while it is unfolded.
const REPORT_TENTHS: u16 = 4;

/// The report's place and the terminal's, in the right column `area`.
pub(super) fn split_right(area: Rect, folded: bool) -> (Rect, Rect) {
    let report_height = match folded {
        true => 1,
        false => area.height * REPORT_TENTHS / 10,
    };
    let report = Rect { height: report_height, ..area };
    let dock = Rect { y: area.y + report_height, height: area.height - report_height, ..area };
    (report, dock)
}

/// The report's title: folded or not, and what it reviewed.
pub(super) fn report_title(branch: Option<&str>, commit: Option<&str>, folded: bool) -> String {
    let arrow = match folded {
        true => "▸",
        false => "▾",
    };
    let mut title = format!("{arrow} {} · {}", t("Informe"), branch.unwrap_or(t("cambios sin commitear")));
    if let Some(commit) = commit {
        title.push_str(&format!(" · {commit}"));
    }
    title
}

/// The review a terminal belongs to, from the name the daemon gives it
/// (`pty-review-<run>-<agent>`).
pub(super) fn run_of_terminal(pty: &str) -> Option<&str> {
    let rest = pty.strip_prefix("pty-review-")?;
    let (run, _agent) = rest.rsplit_once('-')?;
    Some(run)
}

impl ReviewState {
    /// Shows review `task`/`pty` on the right: its report above (followed
    /// from its first line), its agent's terminal below, gone into.
    pub(in crate::tui) async fn show_terminal(&mut self, task: &str, pty: &str) {
        self.dock.wanted = Some(pty.to_string());
        self.dock.show(task).await;
        self.shown_terminal = Some((task.to_string(), pty.to_string()));
        let is_followed = run_of_terminal(pty).is_some_and(|run| self.run_id.as_deref() == Some(run));
        if let (Some(run), false) = (run_of_terminal(pty), is_followed) {
            let filed = (self.base.clone(), self.branch.clone());
            self.follow_run(run, filed);
        }
        self.open_drawer();
    }

    /// Back to the report drawer: another review, not in a terminal, is shown.
    pub(super) fn leave_terminal(&mut self) {
        self.shown_terminal = None;
        self.dock.let_go();
    }

    /// Whether the keyboard is in the review's terminal.
    pub(in crate::tui) fn in_terminal(&self) -> bool {
        self.shown_terminal.is_some() && self.dock.focused
    }

    /// A key for the review's terminal, which is fitted to the dock first.
    pub(in crate::tui) fn terminal_key(&mut self, key: crossterm::event::KeyEvent) {
        let (rows, cols) = self.dock_size.get();
        self.dock.fit(rows, cols);
        self.dock.key(key);
    }

    pub(super) fn fold_report(&mut self) {
        self.report_folded = !self.report_folded;
    }

    /// `D`: asks to delete the report shown, keeping the conversation.
    pub(super) fn ask_to_forget_report(&mut self) {
        let Some(id) = self.run_id.clone() else { return };
        self.status = t("¿Borrar el informe de esta review? (y/n)").into();
        self.pending_forget = Some(id);
    }

    /// The answer to that: `y` deletes it everywhere, anything else keeps it.
    pub(super) fn answer_forget(&mut self, confirmed: bool) {
        let Some(id) = self.pending_forget.take() else { return };
        self.status.clear();
        if !confirmed {
            return;
        }
        self.output.clear();
        self.has_document = false;
        tokio::spawn(async move {
            let _ = crate::request_data(json!({ "id": "1", "cmd": "review.forget_report", "run_id": id })).await;
        });
    }

    /// The right column of a review in a terminal.
    pub(super) fn draw_right(&self, frame: &mut ratatui::Frame, area: Rect) {
        let (report, dock) = split_right(area, self.report_folded);
        let (branch, commit) = self.filed_branch_and_commit();
        let title = report_title(branch.as_deref(), commit.as_deref(), self.report_folded);
        let title_line = Line::from(Span::styled(title, Style::new().add_modifier(Modifier::BOLD)));
        match self.report_folded {
            true => frame.render_widget(Paragraph::new(title_line), report),
            false => {
                let body = match self.output.trim().is_empty() {
                    true => t("El agente hace la review en su terminal; aquí aparecerá el informe cuando lo termine.").to_string(),
                    false => self.output.clone(),
                };
                let block = Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(Style::new().fg(Color::DarkGray)).title(title_line);
                let paragraph = Paragraph::new(body).block(block).wrap(Wrap { trim: false }).scroll((self.scroll, 0));
                frame.render_widget(paragraph, report);
            }
        }
        let inner = self.dock.inner(dock);
        self.dock_size.set((inner.height, inner.width));
        self.dock.draw(frame, dock);
    }

    /// What the shown review compared, as filed.
    fn filed_branch_and_commit(&self) -> (Option<String>, Option<String>) {
        let branch = self.filed.as_ref().and_then(|(_, branch)| branch.clone());
        (branch, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn the_report_sits_on_top_and_the_terminal_takes_the_rest() {
        let area = Rect::new(10, 0, 60, 50);
        let (report, dock) = split_right(area, false);
        assert_eq!((report.y, report.height), (0, 20));
        assert_eq!((dock.y, dock.height), (20, 30));
        assert_eq!((dock.x, dock.width), (10, 60));
    }

    #[test]
    fn a_folded_report_keeps_one_line_for_its_title() {
        let (report, dock) = split_right(Rect::new(0, 0, 60, 50), true);
        assert_eq!(report.height, 1);
        assert_eq!((dock.y, dock.height), (1, 49));
    }

    #[test]
    fn a_review_s_terminal_says_which_review_it_is() {
        assert_eq!(run_of_terminal("pty-review-1798446175548-0"), Some("1798446175548"));
        assert_eq!(run_of_terminal("pty-review-17-3-1"), Some("17-3"), "ids with a suffix keep it");
        assert_eq!(run_of_terminal("pty-agent-x"), None);
    }

    #[test]
    fn the_report_s_title_says_what_it_reviewed() {
        assert_eq!(report_title(Some("feat/a"), Some("abc1234"), false), "▾ Informe · feat/a · abc1234");
        assert_eq!(report_title(None, None, true), "▸ Informe · cambios sin commitear");
    }
}
