//! The reviews' rail as Tasks lists the tasks: every project's reviews, each
//! project a heading that folds. The daemon groups and counts them
//! (`review.overview`); this paints that and keeps the cursor where it was.

use std::collections::HashSet;

use crossterm::event::KeyCode;
use serde_json::Value;

use super::runs::{rows_of, run_item, RunRow};
use super::ReviewState;
use crate::tui::sidebar::{ItemStatus, SidebarItem};

/// A project and its reviews, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectRuns {
    pub(super) project: String,
    pub(super) name: String,
    pub(super) runs: Vec<RunRow>,
}

/// A row of the rail: a project's heading, or one of its reviews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RailRow {
    Project(String),
    Run(Box<RunRow>),
}

/// The daemon's groups read; one it cannot read is left out.
pub(super) fn groups_of(list: &[Value]) -> Vec<ProjectRuns> {
    let mut groups = Vec::new();
    for group in list {
        let text = |key: &str| group.get(key).and_then(Value::as_str).map(String::from);
        let (Some(project), Some(name)) = (text("project"), text("name")) else { continue };
        let rows = group.get("rows").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        groups.push(ProjectRuns { project, name, runs: rows_of(rows) });
    }
    groups
}

/// How the reviews go, as the daemon counts them: finished, all of them,
/// and those on their way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RunsSummary {
    pub(super) done: u64,
    pub(super) total: u64,
    pub(super) live: u64,
}

/// The daemon's summary; nothing counted when it says none.
fn summary_of(value: &Value) -> RunsSummary {
    let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    RunsSummary { done: count("done"), total: count("total"), live: count("live") }
}

/// The rail's rows in order: each project's heading, then its reviews
/// unless it is folded.
pub(super) fn rail_rows(groups: &[ProjectRuns], folded: &HashSet<String>) -> Vec<RailRow> {
    let mut rows = Vec::new();
    for group in groups {
        rows.push(RailRow::Project(group.project.clone()));
        if folded.contains(&group.project) {
            continue;
        }
        for run in &group.runs {
            rows.push(RailRow::Run(Box::new(run.clone())));
        }
    }
    rows
}

/// What a row is, to find it again once the list changed.
fn key_of(row: &RailRow) -> String {
    match row {
        RailRow::Project(project) => format!("project:{project}"),
        RailRow::Run(run) => format!("run:{}", run.id),
    }
}

/// The rail's items: a heading per project (folded or not, how many), its
/// reviews under it.
pub(super) fn sidebar_items(groups: &[ProjectRuns], folded: &HashSet<String>) -> Vec<SidebarItem> {
    let mut items = Vec::new();
    for row in rail_rows(groups, folded) {
        let item = match &row {
            RailRow::Project(project) => heading(groups, project, folded.contains(project)),
            RailRow::Run(run) => run_item(run),
        };
        items.push(item);
    }
    items
}

fn heading(groups: &[ProjectRuns], project: &str, is_folded: bool) -> SidebarItem {
    let mut name = project.to_string();
    let mut count = 0;
    for group in groups {
        if group.project == project {
            name = group.name.to_uppercase();
            count = group.runs.len();
        }
    }
    let arrow = match is_folded {
        true => "▸",
        false => "▾",
    };
    SidebarItem::new(format!("{arrow} {name}  {count}"), String::new(), ItemStatus::Idle)
}

impl ReviewState {
    /// The rail's rows as shown now.
    pub(super) fn run_rows(&self) -> Vec<RailRow> {
        rail_rows(&self.runs, &self.runs_folded)
    }

    /// The overview (`groups` and `summary`) arrived or changed. The cursor
    /// stays on the row it was on.
    pub(super) fn apply_runs(&mut self, view: Value) {
        let was_on = self.run_rows().get(self.runs_selected).map(key_of);
        let groups = view.get("groups").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        self.runs = groups_of(groups);
        self.runs_summary = view.get("summary").map(summary_of).unwrap_or_default();
        self.runs_selected = 0;
        for (index, row) in self.run_rows().iter().enumerate() {
            if Some(key_of(row)) == was_on {
                self.runs_selected = index;
            }
        }
    }

    /// The review under the cursor, if the cursor is on one.
    pub(super) fn selected_run(&self) -> Option<RunRow> {
        match self.run_rows().get(self.runs_selected) {
            Some(RailRow::Run(run)) => Some((**run).clone()),
            _ => None,
        }
    }

    /// A key on the reviews' rail: the arrows move along it, the rest is
    /// the row's (`runs_key`).
    pub(super) fn runs_rail_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Up => self.runs_selected = self.runs_selected.saturating_sub(1),
            KeyCode::Down => {
                if self.runs_selected + 1 < self.run_rows().len() {
                    self.runs_selected += 1;
                }
            }
            KeyCode::Enter => {
                self.runs_key('\n');
            }
            KeyCode::Char('d') => {
                self.runs_key('d');
            }
            _ => {}
        }
    }

    /// Folds or unfolds the project under the cursor. False when it is on a review.
    pub(super) fn fold_selected_project(&mut self) -> bool {
        let Some(RailRow::Project(project)) = self.run_rows().get(self.runs_selected).cloned() else { return false };
        if !self.runs_folded.remove(&project) {
            self.runs_folded.insert(project);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(id: &str, cwd: &str, state: &str) -> Value {
        json!({ "id": id, "cwd": cwd, "base": "main", "branch": format!("feat/{id}"), "agents": "claude", "state": state, "stage": null, "synthesis": false, "in_terminal": true, "task": null, "terminals": [], "activity": null })
    }

    fn groups() -> Vec<Value> {
        vec![
            json!({ "project": "/r/deitu", "name": "deitu", "rows": [run("2", "/r/deitu", "running"), run("1", "/r/deitu", "done")] }),
            json!({ "project": "/r/aps", "name": "aps", "rows": [] }),
        ]
    }

    /// The daemon's overview of those groups.
    fn overview(groups: Vec<Value>) -> Value {
        json!({ "groups": groups, "summary": { "done": 1, "total": 2, "live": 1 } })
    }

    #[test]
    fn every_project_is_a_heading_with_its_reviews_under_it() {
        let groups = groups_of(&groups());
        let items = sidebar_items(&groups, &HashSet::new());
        let labels: Vec<String> = items.iter().map(|item| item.label.trim().to_string()).collect();
        assert_eq!(labels, ["▾ DEITU  2", "feat/2", "feat/1", "▾ APS  0"]);
    }

    #[test]
    fn a_folded_project_keeps_its_heading_and_hides_its_reviews() {
        let groups = groups_of(&groups());
        let folded = HashSet::from(["/r/deitu".to_string()]);
        let rows = rail_rows(&groups, &folded);
        assert_eq!(rows, [RailRow::Project("/r/deitu".into()), RailRow::Project("/r/aps".into())]);
        assert!(sidebar_items(&groups, &folded)[0].label.starts_with("▸"));
    }

    #[test]
    fn the_cursor_stays_on_its_review_when_the_list_changes() {
        let mut state = ReviewState::new("/r/deitu".to_string());
        state.apply_runs(overview(groups()));
        state.runs_selected = 2;
        assert_eq!(state.selected_run().map(|run| run.id), Some("1".to_string()));

        let mut newer = groups();
        newer[0]["rows"] = json!([run("3", "/r/deitu", "queued"), run("2", "/r/deitu", "running"), run("1", "/r/deitu", "done")]);
        state.apply_runs(overview(newer));
        assert_eq!(state.selected_run().map(|run| run.id), Some("1".to_string()));
    }

    #[test]
    fn enter_on_a_heading_folds_and_unfolds_its_project() {
        let mut state = ReviewState::new("/r/deitu".to_string());
        state.apply_runs(overview(groups()));
        assert!(state.fold_selected_project());
        assert_eq!(state.run_rows().len(), 2, "deitu folded, aps listed");
        assert!(state.fold_selected_project());
        assert_eq!(state.run_rows().len(), 4);
        state.runs_selected = 1;
        assert!(!state.fold_selected_project(), "a review is not folded");
    }

    #[test]
    fn the_summary_painted_is_the_daemon_s() {
        let mut state = ReviewState::new("/r/deitu".to_string());
        state.apply_runs(json!({ "groups": groups(), "summary": { "done": 7, "total": 9, "live": 3 } }));
        assert_eq!(state.runs_summary, RunsSummary { done: 7, total: 9, live: 3 }, "not counted from the rows");
        state.apply_runs(json!({ "groups": groups() }));
        assert_eq!(state.runs_summary, RunsSummary::default(), "none said, none painted");
    }
}
