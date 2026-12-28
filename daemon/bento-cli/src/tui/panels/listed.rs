//! The Docker and Notes lists read off the loop, and the detail of the row
//! picked once it stays picked. The tick awaited `docker ps` inline every two
//! seconds, opening a tab waited for its list before its first frame, and
//! each arrow fetched the row's logs on the way.

use std::time::Instant;

use ratatui::text::Line;
use serde_json::{json, Value};

use super::{docker_tab, Panel};
use crate::i18n::t;
use crate::tui::listing;
use crate::tui::nav::Tab;

/// Whether the tab's list is the daemon's `docker.list` or `notes.list`,
/// read off the loop. Tasks and Jira have readers of their own.
pub(super) fn lists_off_loop(tab: Tab) -> bool {
    matches!(tab, Tab::Docker | Tab::Notes | Tab::Rules)
}

fn list_body(tab: Tab, cwd: &str) -> Value {
    match tab {
        Tab::Docker => json!({ "id": "1", "cmd": "docker.list" }),
        // Every project with its rules; `cwd` marks the one the CLI runs in.
        Tab::Rules => json!({ "id": "1", "cmd": "rules.tree", "cwd": cwd }),
        _ => json!({ "id": "1", "cmd": "notes.list" }),
    }
}

impl Panel {
    /// Asks for the list off the loop, unless a read is still out.
    pub(super) fn start_listing(&mut self) {
        let body = list_body(self.tab, &self.cwd);
        self.listing.start(async move { crate::request_data(body).await.map_err(|error| error.to_string()) });
    }

    /// Reads the list and waits for it: the user asked, or something they
    /// did has to show in it right away.
    pub(super) async fn list_now(&mut self) {
        let listed = crate::request_data(list_body(self.tab, &self.cwd)).await.map_err(|error| error.to_string());
        self.listed(listed).await;
    }

    /// The list arrived: shown on the row wanted (the one picked last run)
    /// or the one it was on.
    pub(super) async fn listed(&mut self, listed: Result<Value, String>) {
        let is_fresh = self.wanted.is_some();
        let previous = self.wanted.take().or_else(|| self.selected().map(|entry| entry.key.clone()));
        match listed {
            Ok(data) => {
                self.entries = match self.tab {
                    Tab::Docker => listing::container_entries(&data),
                    Tab::Rules => self.rules_listed(&data),
                    _ => self.notes_listed(&data),
                };
                self.status.clear();
            }
            Err(error) => self.status = error,
        }
        self.reselect(previous).await;
        // Landing on the row it was told to, the selection did not move, and
        // its detail was never read.
        if is_fresh {
            self.load_detail().await;
        }
    }

    /// The row stayed picked: its docked terminal, its live log or its logs.
    pub(super) async fn settled(&mut self) {
        let Some(key) = self.settle.take_due(Instant::now()) else { return };
        let is_still_picked = self.selected().is_some_and(|entry| entry.key == key);
        if !is_still_picked {
            return;
        }
        if let Some(tasks) = &mut self.tasks {
            tasks.dock.show(&key).await;
            return;
        }
        if self.docker.following {
            self.follow_log(&key);
            return;
        }
        let errors_only = self.docker.errors_only;
        self.logs_in.start(async move {
            let logs = docker_tab::logs(&key, errors_only).await.map_err(|error| error.to_string());
            (key, logs)
        });
    }

    /// A container's logs came in: shown if it is still the one picked.
    pub(super) fn logs_arrived(&mut self, key: &str, logs: Result<Vec<Line<'static>>, String>) {
        let is_still_picked = self.selected().is_some_and(|entry| entry.key == key);
        if !is_still_picked {
            return;
        }
        match logs {
            Ok(lines) => self.detail_arrived(lines),
            Err(error) => self.status = error,
        }
    }

    /// Starts, stops or restarts the selected container off the loop: `docker
    /// stop` takes seconds, and the panel froze for all of them.
    pub(super) fn container(&mut self, cmd: &str) {
        let Some(entry) = self.selected() else { return };
        let request = json!({ "id": "1", "cmd": cmd, "data": entry.key });
        self.notice = t("Cargando…").into();
        self.acted.start(async move { crate::request_data(request).await.map(|_| ()).map_err(|error| error.to_string()) });
    }

    /// The container answered: the list and its detail are read again.
    pub(super) async fn container_done(&mut self, done: Result<(), String>) {
        self.notice.clear();
        if let Err(error) = done {
            self.status = error;
            return;
        }
        self.start_listing();
        self.load_detail().await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::Panel;
    use crate::tui::nav::Tab;
    use ratatui::text::Line;
    use serde_json::json;

    fn containers() -> serde_json::Value {
        json!([{ "name": "web", "state": "running" }, { "name": "db", "state": "running" }])
    }

    #[tokio::test]
    async fn a_list_read_off_the_loop_lands_on_the_row_wanted_and_fetches_its_detail_later() {
        let mut panel = Panel::new(Tab::Docker, "/repo");
        panel.wanted = Some("db".into());
        panel.listed(Ok(containers())).await;
        assert_eq!(panel.selected().map(|entry| entry.key.as_str()), Some("db"));
        assert!(panel.settle.deadline().is_some(), "its logs are asked for once it stays picked");
        assert!(panel.detail.lines().is_empty(), "not on the way");
    }

    #[tokio::test]
    async fn a_list_that_could_not_be_read_says_why_and_keeps_the_rows() {
        let mut panel = Panel::new(Tab::Docker, "/repo");
        panel.listed(Ok(containers())).await;
        panel.listed(Err("el daemon no respondió".into())).await;
        assert_eq!((panel.entries.len(), panel.status.as_str()), (2, "el daemon no respondió"));
    }

    #[tokio::test]
    async fn logs_for_a_row_left_meanwhile_are_not_shown() {
        let mut panel = Panel::new(Tab::Docker, "/repo");
        panel.listed(Ok(containers())).await;
        panel.logs_arrived("db", Ok(vec![Line::raw("db's log")]));
        assert!(panel.detail.lines().is_empty());
    }
}
