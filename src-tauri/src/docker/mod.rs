// Shared Docker plumbing (used by the Docker panel and the DB panel) plus the
// container-management commands: list, start/stop/restart, logs.

use std::collections::HashMap;
use std::sync::Mutex;

use bento_docker::log_follow::{self, Follow, LogLine};
use tauri::{AppHandle, Emitter};

pub(crate) mod devcontainer;
pub(crate) mod isolate;




pub use bento_docker::docker_bin;

// These shell out to docker, which can take seconds (restart stops + starts the
// container). They're `async` + run on a blocking pool so the UI thread never
// freezes while waiting.

/// Every container, read and parsed by `bento_docker`, as the daemon lists
/// them for the CLI and the phone.
#[tauri::command]
pub async fn docker_list() -> Vec<bento_docker::Container> {
    tauri::async_runtime::spawn_blocking(bento_docker::list).await.unwrap_or_default()
}

/// The containers by compose project, as every client lists them.
#[tauri::command]
pub fn docker_groups(containers: Vec<bento_docker::Container>) -> Vec<bento_docker::ProjectGroup> {
    bento_docker::group_by_project(&containers)
}

/// The pages the task at `path` serves now and the routes they are reached
/// by (`bento_docker::pages`), the project's own routes first. Nothing of the
/// project is started.
#[tauri::command]
pub async fn docker_task_pages(
    path: String,
    terminals: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>,
) -> Result<bento_docker::routes_view::TaskPages, String> {
    // What the worktree's terminals serve without Docker, as the daemon sees it.
    let ask = serde_json::json!({ "cmd": "terminals.ports", "cwd": path });
    let answer = terminals.request_within(ask, LOCAL_PORTS_WAIT).await.unwrap_or_default();
    let local: Vec<u16> = serde_json::from_value(answer).unwrap_or_default();
    let pages = tauri::async_runtime::spawn_blocking(move || bento_review::web_routes::task_pages(&path, &local))
    .await
    .unwrap_or_default();
    Ok(pages)
}

// Finding the listening ports runs a system tool (lsof, netstat): a daemon
// slower than this leaves only the stack's pages.
const LOCAL_PORTS_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The routes saved for the project `folder` is in.
#[tauri::command]
pub fn web_routes_get(folder: String) -> Vec<bento_review::web_routes::WebRoute> {
    bento_review::web_routes::load(&folder)
}

/// Saves the project's routes, each checked by the core first; none goes
/// back to what Bento detects.
#[tauri::command]
pub fn web_routes_set(folder: String, routes: Vec<bento_review::web_routes::WebRoute>) -> Result<(), bento_review::web_routes::RouteProblem> {
    bento_review::web_routes::save_checked(&folder, &routes)
}

/// The containers of the task at `path`, by the same rule.
#[tauri::command]
pub fn docker_task_containers(path: String, containers: Vec<bento_docker::Container>) -> Vec<bento_docker::Container> {
    bento_docker::task_containers(&path, &containers)
}

async fn run_action(action: &'static str, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::action(action, &id))
        .await
        .map_err(|e| e.to_string())?
}

/// Starts or stops the containers shown of a compose project.
#[tauri::command]
pub async fn docker_group_action(action: String, names: Vec<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::group_action(&action, &names))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn docker_start(id: String) -> Result<(), String> {
    run_action("start", id).await
}

#[tauri::command]
pub async fn docker_stop(id: String) -> Result<(), String> {
    run_action("stop", id).await
}

#[tauri::command]
pub async fn docker_restart(id: String) -> Result<(), String> {
    run_action("restart", id).await
}

#[tauri::command]
pub async fn docker_logs(id: String, tail: u32) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::logs(&id, tail))
        .await
        .map_err(|e| e.to_string())?
}

/// Why a stopped container stopped (`bento_docker::stopped`): its exit code
/// and the log lines that tell why.
#[tauri::command]
pub async fn docker_stopped_reason(id: String, status: String) -> Result<bento_docker::stopped::Stopped, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::stopped::why(&id, &status))
        .await
        .map_err(|e| e.to_string())?
}

/// The state of each page a worktree's list shows, in its order.
#[tauri::command]
pub async fn worktree_page_states(worktree_path: String, pages: Vec<bento_docker::port_probe::ServiceUrl>) -> Result<Vec<bento_docker::page_state::PageState>, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::page_state::page_states(&worktree_path, &pages))
        .await
        .map_err(|e| e.to_string())
}

/// Main's names as the worktree's own addresses (`bento_docker::own_names`).
#[tauri::command]
pub async fn worktree_own_names(worktree_path: String) -> Result<Vec<bento_docker::own_names::OwnName>, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::own_names::worktree_own_names(&worktree_path))
        .await
        .map_err(|e| e.to_string())
}

// --- Live logs, followed by the core (`bento_docker::log_follow`) and sent as events ---

/// The logs being followed, by container or stack: taking one out stops it.
#[derive(Default)]
pub struct LogStreams(Mutex<HashMap<String, Follow>>);

/// Sends the lines to the window as `event`, the ones that arrived together in
/// one event, for as long as it is followed.
fn emitting(app: AppHandle, event: String) -> impl FnMut(Vec<LogLine>) -> bool + Clone + Send + 'static {
    move |lines| app.emit(&event, lines).is_ok()
}

#[tauri::command]
pub fn docker_logs_follow(
    id: String,
    tail: u32,
    app: AppHandle,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    // The one before stops first, or both would write to the same panel.
    state.0.lock().unwrap().remove(&id);
    let follow = log_follow::container(&id, tail, emitting(app, format!("docker-logs-{id}")))?;
    state.0.lock().unwrap().insert(id, follow);
    Ok(())
}

#[tauri::command]
pub fn docker_logs_stop(id: String, state: tauri::State<LogStreams>) -> Result<(), String> {
    state.0.lock().unwrap().remove(&id);
    Ok(())
}

// --- Exec terminal: argv to open a shell inside a container (run in a PTY) ---

#[tauri::command]
pub fn docker_exec_argv(container: String) -> Result<Vec<String>, String> {
    let docker = docker_bin().ok_or("docker no encontrado")?;
    bento_docker::exec_shell_argv(&docker, &container)
}

// --- docker-compose isolation: per-worktree override with remapped subnet + container names ---

/// Starts a task's stack, as the core does for every client
/// (`bento_docker::compose::up_task`): `no-compose` when it has none.
#[tauri::command]
pub async fn docker_compose_up(worktree_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        bento_docker::compose::up_task(&worktree_path)
    })
        .await
        .map_err(|e| e.to_string())?
}

/// Runs `docker compose down` in the given worktree directory to stop and remove
/// the containers, networks, and anonymous volumes created for that task.
/// Silently succeeds if there is no compose file or Docker is not available.
#[tauri::command]
pub async fn docker_compose_down(worktree_path: String) -> Result<(), String> {
    // Shared with the daemon, which stops a task's stack the same way when
    // the CLI deletes it.
    tauri::async_runtime::spawn_blocking(move || bento_docker::compose::down_task(&worktree_path))
        .await
        .map_err(|e| e.to_string())?
}

/// The error lines of a container's log, each with its trace, by the rule
/// the CLI filters with too (`bento_docker::log_filter`).
#[tauri::command]
pub fn docker_error_lines(text: String) -> Vec<String> {
    bento_docker::log_filter::error_lines(&text)
}

/// Follows the log of every service of a task's stack, as the event
/// `docker-compose-logs-<stack>` (`bento_core::worktree_names::stack_name`).
#[tauri::command]
pub fn docker_compose_logs_follow(
    worktree_path: String,
    tail: u32,
    app: AppHandle,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    let key = format!("compose:{worktree_path}");
    state.0.lock().unwrap().remove(&key);
    let dir = bento_core::worktree_names::stack_name(&worktree_path);
    let follow = log_follow::stack(&worktree_path, tail, emitting(app, format!("docker-compose-logs-{dir}")))?;
    state.0.lock().unwrap().insert(key, follow);
    Ok(())
}

/// The last lines of every service of a worktree's stack.
#[tauri::command]
pub async fn docker_compose_logs(worktree_path: String, tail: u32) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || log_follow::stack_logs(&worktree_path, tail))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn docker_compose_logs_stop(
    worktree_path: String,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    state.0.lock().unwrap().remove(&format!("compose:{worktree_path}"));
    Ok(())
}
