//! Comandos de worktrees. La lógica vive en `bento_review::{worktrees, tasks}`,
//! compartida con el daemon y el CLI.

pub use bento_review::worktrees::WorktreeInfo;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_worktree_list(repo: String) -> Result<Vec<WorktreeInfo>, String> {
    blocking(move || Ok(bento_review::worktrees::list(&repo))).await
}

#[tauri::command]
pub async fn git_worktree_add(
    repo: String,
    path: String,
    branch: String,
    base: String,
) -> Result<(), String> {
    blocking(move || bento_review::tasks::create_at(&repo, &path, &branch, &base)).await
}

/// Makes a task from its name as every client does, by asking the daemon
/// (`tasks.new`): its branch and folder named, the worktree made, its Docker
/// stack isolated. `{ path, isolate, noCompose, isolateError }`.
#[tauri::command]
pub async fn task_new(repo: String, name: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let request = serde_json::json!({ "cmd": "tasks.new", "cwd": repo, "data": name });
    daemon.request_within(request, std::time::Duration::from_secs(180)).await
}

/// Deletes a task as every client does, by asking the daemon (`tasks.delete`):
/// its stack stopped, worktree and branch gone, its terminals closed, its
/// agents' history dropped. Composed once there instead of here as well.
#[tauri::command]
pub async fn task_delete(
    repo: String,
    path: String,
    force: bool,
    branch: Option<String>,
    daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>,
) -> Result<(), String> {
    let request = serde_json::json!({ "cmd": "tasks.delete", "cwd": repo, "path": path, "force": force, "data": branch });
    daemon.request_within(request, std::time::Duration::from_secs(180)).await.map(|_| ())
}

#[tauri::command]
pub async fn git_worktree_remove(
    repo: String,
    path: String,
    force: bool,
    branch: Option<String>,
) -> Result<(), String> {
    blocking(move || bento_review::tasks::remove_with_branch(&repo, &path, force, branch.as_deref()))
        .await
}
