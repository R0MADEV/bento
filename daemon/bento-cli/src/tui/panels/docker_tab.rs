//! The Docker tab's own part of the panel: a container's logs for the pane,
//! read once or followed live, and starting, stopping or restarting it. Apart from `panels.rs` to keep
//! it in budget.

use ratatui::text::Line;
use serde_json::json;

use super::docker_log::{scroll_after, Arrival};
use super::Panel;
use crate::i18n::t;

/// Log lines asked for a container: enough to see what it was doing.
const LOG_ROWS: u64 = 200;

/// The newest lines a container logged, as they came, or only its errors.
pub(super) async fn logs(container: &str, errors_only: bool) -> std::io::Result<Vec<Line<'static>>> {
    let logs = crate::request_data(json!({ "id": "1", "cmd": "docker.logs", "data": container, "rows": LOG_ROWS })).await?;
    Ok(shown(logs.as_str().unwrap_or_default(), errors_only))
}

/// The lines the pane shows: all of them, or only the errors with their
/// traces, by the rule the app filters with (`bento_docker::log_filter`).
fn shown(logs: &str, errors_only: bool) -> Vec<Line<'static>> {
    if errors_only {
        let mut lines = Vec::new();
        for line in bento_docker::log_filter::error_lines(logs) {
            lines.push(Line::raw(line));
        }
        return lines;
    }
    let mut lines = Vec::new();
    for line in logs.lines() {
        lines.push(Line::raw(line.to_string()));
    }
    lines
}

impl Panel {
    /// A key of the Docker tab: true when it was one. `x` starts or stops the
    /// container, `R` restarts it, `f` follows its log, `e` shows only its errors.
    pub(super) async fn docker_key(&mut self, code: crossterm::event::KeyCode) -> bool {
        use crossterm::event::KeyCode;
        match code {
            KeyCode::Char('x') => {
                let Some(cmd) = self.toggle_now().await else { return true };
                self.container(cmd).await;
            }
            KeyCode::Char('R') => self.container("docker.restart").await,
            KeyCode::Char('e') => {
                self.docker.errors_only = !self.docker.errors_only;
                // The live one has its lines at hand; the other is read again.
                if !self.show_live() {
                    self.load_detail().await;
                }
            }
            KeyCode::Char('f') => self.toggle_follow().await,
            _ => return false,
        }
        true
    }

    /// What flips the selected container as it is now: the list can be a couple
    /// of seconds behind, and would stop once more one that just stopped. None
    /// when it is gone, since the selection is another's by then.
    async fn toggle_now(&mut self) -> Option<&'static str> {
        let asked = self.selected()?.key.clone();
        self.refresh(true).await;
        let entry = self.selected().filter(|entry| entry.key == asked)?;
        Some(super::listing::toggle_command(entry))
    }

    /// Follows the log of each container picked from now on, or stops. What
    /// was followed stays on screen.
    async fn toggle_follow(&mut self) {
        self.docker.following = !self.docker.following;
        if self.docker.following {
            self.load_detail().await;
            return;
        }
        self.docker.let_go();
    }

    /// Starts on `container`'s live log, from its last lines.
    pub(super) fn follow_log(&mut self, container: &str) {
        // Another log's end is not this one's.
        self.notice.clear();
        match self.docker.follow(container) {
            Ok(()) => self.detail_arrived(Vec::new()),
            Err(error) => self.status = error,
        }
    }

    /// What the live log wrote, on screen; its end is said, not just seen.
    pub(super) fn log_arrived(&mut self, arrival: Arrival) {
        if arrival == Arrival::Ended {
            self.notice = t("El log se ha acabado: el contenedor no está en marcha").to_string();
            return;
        }
        self.show_live();
    }

    /// The live log as it is now, keeping to its end. False when none is on.
    fn show_live(&mut self) -> bool {
        let Some(lines) = self.docker.lines() else { return false };
        let end_before = self.detail_end();
        self.detail = lines;
        self.browser.scroll = scroll_after(self.browser.scroll, end_before, self.detail_end());
        true
    }

    /// The pane's title while a log is followed: its container, and that it is live.
    pub(super) fn live_title(&self) -> Option<String> {
        if !self.docker.is_live() {
            return None;
        }
        self.selected().map(|entry| format!("{} · ● {}", entry.item.label, t("en vivo")))
    }

    /// Runs a daemon command on the selected container, then shows the result.
    pub(super) async fn container(&mut self, cmd: &str) {
        let Some(entry) = self.selected() else { return };
        let request = json!({ "id": "1", "cmd": cmd, "data": entry.key });
        if let Err(error) = crate::request_data(request).await {
            self.status = error.to_string();
            return;
        }
        self.refresh(true).await;
        self.load_detail().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line<'static>]) -> Vec<String> {
        let mut out = Vec::new();
        for line in lines {
            out.push(line.to_string());
        }
        out
    }

    #[test]
    fn only_the_errors_show_when_asked_with_their_trace() {
        let logs = "GET / 200\n[ERROR] boom\n    at main.rs:3\nready";
        assert_eq!(text(&shown(logs, true)), ["[ERROR] boom", "    at main.rs:3"]);
        assert_eq!(text(&shown(logs, false)).len(), 4, "every line otherwise");
    }
}
