// Shared Docker plumbing (used by the Docker panel and the DB panel) plus the
// container-management commands: list, start/stop/restart, logs.

use std::collections::HashMap;
use std::sync::Mutex;

use bento_docker::log_follow::{self, Follow, LogLine};
use tauri::{AppHandle, Emitter};

pub(crate) mod devcontainer;
pub(crate) mod isolate;




pub use bento_docker::{docker_bin, is_safe_container};

// These shell out to docker, which can take seconds (restart stops + starts the
// container). They're `async` + run on a blocking pool so the UI thread never
// freezes while waiting.

/// Every container, read and parsed by `bento_docker`, as the daemon lists
/// them for the CLI and the phone.
#[tauri::command]
pub async fn docker_list() -> Vec<bento_docker::Container> {
    tauri::async_runtime::spawn_blocking(bento_docker::list).await.unwrap_or_default()
}

/// For each task path, whether its stack is up, by the rule every client
/// uses (`bento_docker::task_is_running`).
/// The containers by compose project, as every client lists them.
#[tauri::command]
pub fn docker_groups(containers: Vec<bento_docker::Container>) -> Vec<bento_docker::ProjectGroup> {
    bento_docker::group_by_project(&containers)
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
    if !is_safe_container(&container) {
        return Err("contenedor inválido".into());
    }
    let bin = docker_bin().ok_or("docker no encontrado")?;
    // Prefer bash (Tab completion via readline); fall back to sh when it's absent.
    Ok(vec![
        bin,
        "exec".into(),
        "-it".into(),
        container,
        "sh".into(),
        "-c".into(),
        "command -v bash >/dev/null 2>&1 && exec bash || exec sh".into(),
    ])
}

// --- docker-compose isolation: per-worktree override with remapped subnet + container names ---

/// Starts a task's stack, as the core does for every client
/// (`bento_docker::compose::up_task`): `no-compose` when it has none.
#[tauri::command]
pub async fn docker_compose_up(worktree_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::compose::up_task(&worktree_path))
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
/// `docker-compose-logs-<dir>`.
#[tauri::command]
pub fn docker_compose_logs_follow(
    worktree_path: String,
    tail: u32,
    app: AppHandle,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    let key = format!("compose:{worktree_path}");
    state.0.lock().unwrap().remove(&key);
    let dir = std::path::Path::new(&worktree_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "compose".into());
    let follow = log_follow::stack(&worktree_path, tail, emitting(app, format!("docker-compose-logs-{dir}")))?;
    state.0.lock().unwrap().insert(key, follow);
    Ok(())
}

#[tauri::command]
pub fn docker_compose_logs_stop(
    worktree_path: String,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    state.0.lock().unwrap().remove(&format!("compose:{worktree_path}"));
    Ok(())
}
