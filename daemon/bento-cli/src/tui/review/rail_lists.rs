//! What each tab of the rail lists, asked for off the event loop: the
//! folders on disk, the branches and PRs from the daemon, and the reviews,
//! heard as they change (`runs`).

use serde_json::{json, Value};

use super::{format, Fetched, Focus, ReviewState, SidebarTab};

impl ReviewState {
    /// Rereads the folder being looked at.
    pub(super) fn refresh_browse(&mut self) {
        self.browse_dirs = format::subdirs(&self.browse_path);
        self.projects_selected = 0;
    }

    /// Switches tab now and asks for its contents in the background — the tab
    /// is usable immediately, and the rows appear when the daemon answers.
    pub(super) fn request_sidebar_tab(&mut self, tab: SidebarTab) {
        if matches!(tab, SidebarTab::Reviews) {
            self.open_runs();
            return;
        }
        if matches!(tab, SidebarTab::Projects) {
            self.open_projects();
            return;
        }
        let cwd = self.cwd.clone();
        let body = match &tab {
            // Handled above: the folder is read from disk, and the reviews
            // are heard as they change.
            SidebarTab::Projects | SidebarTab::Reviews => return,
            SidebarTab::Branches => json!({ "id": "1", "cmd": "review.branches", "cwd": cwd }),
            SidebarTab::Prs => json!({ "id": "1", "cmd": "review.prs", "cwd": cwd }),
        };
        let wrap: fn(Vec<Value>) -> Fetched = match &tab {
            SidebarTab::Projects | SidebarTab::Reviews => return,
            SidebarTab::Branches => |rows| {
                Fetched::Branches(format::strings(&rows))
            },
            SidebarTab::Prs => Fetched::Prs,
        };
        self.sidebar_tab = tab;
        self.focus = Focus::Sidebar;
        self.spawn_list_request(body, wrap);
    }

    /// Runs one list request off the event loop and posts its result back.
    pub(super) fn spawn_list_request(&mut self, body: Value, wrap: fn(Vec<Value>) -> Fetched) {
        // What's shown always belongs to the in-flight request: if it fails, the
        // previous list stayed on screen under the new project's
        // name — the rail said "PRs (1)" for one repo and showed another's.
        self.apply_fetched(wrap(Vec::new()));
        self.begin_request();
        let tx = self.work_tx.clone();
        tokio::spawn(async move {
            let result = match crate::request_data(body).await {
                Ok(value) => wrap(value.as_array().cloned().unwrap_or_default()),
                Err(error) => Fetched::Failed(error.to_string()),
            };
            let _ = tx.send(result);
        });
    }
}
