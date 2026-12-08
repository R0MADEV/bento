// Shared Docker plumbing (used by the Docker panel and the DB panel) plus the
// container-management commands: list, start/stop/restart, logs.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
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

#[tauri::command]
pub fn docker_running_tasks(paths: Vec<String>, containers: Vec<bento_docker::Container>) -> Vec<bool> {
    bento_docker::running_tasks(&paths, &containers)
}

async fn run_action(action: &'static str, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::action(action, &id))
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

// --- Live logs: `docker logs -f` streamed to the frontend via events ---

// Running follow processes, keyed by container, so they can be stopped.
#[derive(Default)]
pub struct LogStreams(Mutex<HashMap<String, Child>>);

fn pipe_lines(reader: impl Read + Send + 'static, app: AppHandle, event: String) {
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            let _ = app.emit(&event, format!("{}\n", line));
        }
    });
}

#[tauri::command]
pub fn docker_logs_follow(
    id: String,
    tail: u32,
    app: AppHandle,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    if !is_safe_container(&id) {
        return Err("contenedor inválido".into());
    }
    // Replace any existing stream for this container.
    let previous = state.0.lock().unwrap().remove(&id);
    if let Some(child) = previous {
        stop_stream(child);
    }
    let bin = docker_bin().ok_or("docker no encontrado")?;
    let tail = tail.to_string();
    let mut child = Command::new(bin)
        .args(["logs", "-f", "--tail", &tail, &id])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let event = format!("docker-logs-{}", id);
    if let Some(o) = child.stdout.take() {
        pipe_lines(o, app.clone(), event.clone());
    }
    if let Some(e) = child.stderr.take() {
        pipe_lines(e, app.clone(), event.clone());
    }
    state.0.lock().unwrap().insert(id, child);
    Ok(())
}

#[tauri::command]
pub fn docker_logs_stop(id: String, state: tauri::State<LogStreams>) -> Result<(), String> {
    let previous = state.0.lock().unwrap().remove(&id);
    if let Some(child) = previous {
        stop_stream(child);
    }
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

/// Runs `docker compose up -d` in the given worktree directory.
#[tauri::command]
pub async fn docker_compose_up(worktree_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let compose_file = format!("{}/docker-compose.yml", worktree_path);
        if !std::path::Path::new(&compose_file).exists() {
            return Err("no-compose".into());
        }
        let bin = match docker_bin() {
            Some(b) => b,
            None => return Err("docker not found".into()),
        };
        let out = Command::new(&bin)
            .args(["compose", "up", "-d", "--remove-orphans"])
            .current_dir(&worktree_path)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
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

// Stream `docker compose logs -f` for all services; emits to event `docker-compose-logs-<dir>`.
#[tauri::command]
pub fn docker_compose_logs_follow(
    worktree_path: String,
    tail: u32,
    app: AppHandle,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    let key = format!("compose:{}", worktree_path);
    let previous = state.0.lock().unwrap().remove(&key);
    if let Some(child) = previous {
        stop_stream(child);
    }
    let bin = docker_bin().ok_or("docker no encontrado")?;
    let tail_s = tail.to_string();
    let mut child = Command::new(&bin)
        .args(["compose", "logs", "-f", "--tail", &tail_s])
        .current_dir(&worktree_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let dir = std::path::Path::new(&worktree_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "compose".into());
    let event = format!("docker-compose-logs-{}", dir);
    if let Some(o) = child.stdout.take() {
        pipe_lines(o, app.clone(), event.clone());
    }
    if let Some(e) = child.stderr.take() {
        pipe_lines(e, app, event);
    }
    state.0.lock().unwrap().insert(key, child);
    Ok(())
}

#[tauri::command]
pub fn docker_compose_logs_stop(
    worktree_path: String,
    state: tauri::State<LogStreams>,
) -> Result<(), String> {
    let key = format!("compose:{}", worktree_path);
    let previous = state.0.lock().unwrap().remove(&key);
    if let Some(child) = previous {
        stop_stream(child);
    }
    Ok(())
}

/// Kills a log stream and reaps it; without the wait() every stop leaves a zombie.
fn stop_stream(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pid_exists(pid: u32) -> bool {
        // `kill -0` still succeeds on an unreaped zombie, so this catches a missing wait().
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[test]
    fn stop_stream_reaps_the_child() {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();

        stop_stream(child);

        assert!(!pid_exists(pid), "child {pid} left as a zombie");
    }
}
