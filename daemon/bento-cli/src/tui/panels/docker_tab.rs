//! The Docker tab's own part of the panel: a container's logs for the pane,
//! and starting, stopping or restarting it. Apart from `panels.rs` to keep
//! it in budget.

use ratatui::text::Line;
use serde_json::json;

use super::Panel;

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
    /// container, `R` restarts it, `e` shows only its log's errors.
    pub(super) async fn docker_key(&mut self, code: crossterm::event::KeyCode) -> bool {
        use crossterm::event::KeyCode;
        match code {
            KeyCode::Char('x') => {
                let Some(entry) = self.selected() else { return true };
                let cmd = super::listing::toggle_command(entry);
                self.container(cmd).await;
            }
            KeyCode::Char('R') => self.container("docker.restart").await,
            KeyCode::Char('e') => {
                self.errors_only = !self.errors_only;
                self.load_detail().await;
            }
            _ => return false,
        }
        true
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
