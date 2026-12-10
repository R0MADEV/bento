//! The command that isolates the task. Everything it decides (subnet, compose
//! override, ports) lives in `bento_docker::isolate`, shared with the daemon
//! and the CLI.

pub use bento_docker::isolate::IsolateResult;

#[tauri::command]
pub async fn docker_compose_isolate(worktree_path: String) -> Result<IsolateResult, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::isolate::isolate(&worktree_path))
        .await
        .map_err(|e| e.to_string())?
}
