//! What the phone can *look at* on the machine: open projects, tasks and
//! containers. All read-only — whatever acts lives on the local socket.

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use bento_core::PtyManager;
use serde_json::json;

use bento_review::task_badges::task_badges;

use super::wire::{TaskProject, TaskSummary};
use super::{authorized, branch_of, Auth, RemoteState};
use crate::ipc::task_overview::{overview, TaskOverview};

// ── /api/projects ─────────────────────────────────────────────────────────────

/// Distinct project directories currently in use — derived from open
/// terminals'/agents' cwds (deduped), each with its current branch. Shared
/// by the HTTP `/api/projects` handler (phone) and the daemon's IPC socket
/// (`projects.list`, for the TUI panel's project picker).
pub(crate) fn list_projects(manager: &PtyManager) -> Vec<serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut projects = Vec::new();
    for info in manager.list() {
        let is_new_project = !info.cwd.is_empty() && seen.insert(info.cwd.clone());
        if !is_new_project {
            continue;
        }
        let branch = branch_of(&info.cwd);
        projects.push(json!({ "cwd": info.cwd, "branch": branch }));
    }
    projects
}

/// The containers, running or not. Read-only: starting and stopping stay
/// on the local socket, where no token is needed to have permission.
pub(super) async fn docker_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(bento_docker::list()).into_response()
}

/// Every project's tasks, as the Tasks panel lists them: the projects are the
/// ones shared with the app (`~/.bento/task-repos.json`), each task with its
/// badges worked out. Read only: making, deleting or rebasing a task stays in
/// the app, where there are confirmations and undo.
pub(super) async fn tasks_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    // Several `git`s per task: off the async workers.
    let manager = state.manager.clone();
    let listed = tokio::task::spawn_blocking(move || {
        let repos = bento_core::task_repos::list().unwrap_or_default();
        let containers = bento_docker::list();
        task_projects(&repos, |repo| {
            // The project's own base, the one the app counts against.
            let base = bento_review::project_settings::load(repo).base;
            let mut rows = overview(repo, &containers, base.as_deref());
            crate::task_agents::fill(&mut rows, &manager);
            rows
        })
    })
    .await;
    match listed {
        Ok(projects) => Json(projects).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// `repos` with their tasks, as `overview_of` reads them: the projects side
/// by side (one after the other, the phone waited for the sum of them all),
/// in the order they were given.
fn task_projects(repos: &[String], overview_of: impl Fn(&str) -> Vec<TaskOverview> + Sync) -> Vec<TaskProject> {
    let read = std::thread::scope(|scope| {
        let mut running = Vec::new();
        for repo in repos {
            let overview_of = &overview_of;
            running.push(scope.spawn(move || overview_of(repo)));
        }
        let mut read = Vec::new();
        for handle in running {
            read.push(handle.join().unwrap_or_default());
        }
        read
    });
    let mut projects = Vec::new();
    let mut rows_of = read.into_iter();
    for repo in repos {
        let mut tasks = Vec::new();
        for row in rows_of.next().unwrap_or_default() {
            tasks.push(summary(row));
        }
        let name = bento_core::task_repos::project_name(repo).to_string();
        projects.push(TaskProject { repo: repo.clone(), name, tasks });
    }
    projects
}

fn summary(row: TaskOverview) -> TaskSummary {
    let badges = task_badges(&row.facts);
    TaskSummary { path: row.task.path, branch: row.task.branch, is_main: row.task.is_main, running: row.running, badges, agents: row.agents }
}

pub(super) async fn projects_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    // A git call per project: off the async workers.
    let manager = state.manager.clone();
    match tokio::task::spawn_blocking(move || list_projects(&manager)).await {
        Ok(projects) => Json(projects).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "could not list the projects").into_response(),
    }
}

/// Whether `path` is one of the tasks of the projects shared with the app.
pub(super) fn is_known_task(path: &str) -> bool {
    let repos = bento_core::task_repos::list().unwrap_or_default();
    for repo in &repos {
        let has_task = bento_review::worktrees::list(repo).iter().any(|task| task.path == path);
        if has_task {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_review::tasks::{Task, TaskStatus, Upstream};

    fn overview(path: &str, changes: u32, behind: u32) -> TaskOverview {
        let task = Task {
            path: path.into(),
            branch: Some("feat/login".into()),
            head: "abc123".into(),
            is_main: false,
            status: TaskStatus { total: changes, ..TaskStatus::default() },
            upstream: Upstream { state: "behind".into(), behind: 1, ..Upstream::default() },
        };
        TaskOverview::new(task, 0, behind, true)
    }

    #[test]
    fn each_project_is_named_by_its_folder_and_its_tasks_carry_their_badges() {
        let repos = vec!["/r/bento/".to_string()];

        let projects = task_projects(&repos, |repo| vec![overview(&format!("{repo}login"), 4, 2)]);

        let listed = serde_json::to_value(&projects).unwrap();
        assert_eq!(listed[0]["name"], "bento");
        assert_eq!(listed[0]["tasks"][0]["path"], "/r/bento/login");
        assert_eq!(listed[0]["tasks"][0]["running"], true);
        let badges = json!([
            { "kind": "aheadBehind", "ahead": 0, "behind": 2 },
            { "kind": "remoteAhead", "count": 1 },
            { "kind": "changes", "count": 4 },
        ]);
        assert_eq!(listed[0]["tasks"][0]["badges"], badges);
    }
}
