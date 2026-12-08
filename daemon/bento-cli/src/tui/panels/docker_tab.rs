//! The Docker tab's own part of the panel: a container's logs for the pane,
//! and starting, stopping or restarting it. Apart from `panels.rs` to keep
//! it in budget.

use ratatui::text::Line;
use serde_json::json;

use super::Panel;

/// Log lines asked for a container: enough to see what it was doing.
const LOG_ROWS: u64 = 200;

/// The newest lines a container logged, as they came.
pub(super) async fn logs(container: &str) -> std::io::Result<Vec<Line<'static>>> {
    let logs = crate::request_data(json!({ "id": "1", "cmd": "docker.logs", "data": container, "rows": LOG_ROWS })).await?;
    Ok(logs.as_str().unwrap_or_default().lines().map(|line| Line::raw(line.to_string())).collect())
}

impl Panel {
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
