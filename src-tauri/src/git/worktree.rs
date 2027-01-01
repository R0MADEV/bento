//! Worktree commands. The logic lives in `bento_review::{worktrees, tasks}`,
//! shared with the daemon and the CLI.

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

/// The worktree of `repo` that has `branch` checked out
/// (`bento_review::worktrees::worktree_of_branch`).
#[tauri::command]
pub async fn git_worktree_of_branch(repo: String, branch: String) -> Result<Option<WorktreeInfo>, String> {
    blocking(move || Ok(bento_review::worktrees::worktree_of_branch(&repo, &branch))).await
}

/// The worktrees Tasks lists: without the ones a review made.
#[tauri::command]
pub async fn git_task_worktrees(repo: String) -> Result<Vec<WorktreeInfo>, String> {
    blocking(move || Ok(bento_review::worktrees::tasks(&repo))).await
}

/// The worktrees Tech Review lists: the ones its reviews made.
#[tauri::command]
pub async fn git_review_worktrees(repo: String) -> Result<Vec<WorktreeInfo>, String> {
    blocking(move || Ok(bento_review::worktrees::reviews(&repo))).await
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

/// The worktree Tech Review looks at `branch` in, as every client asks the
/// daemon for it (`review.worktree`): made as a review's when it has none.
#[tauri::command]
pub async fn review_worktree(repo: String, branch: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let request = serde_json::json!({ "cmd": "review.worktree", "cwd": repo, "data": branch });
    daemon.request_within(request, std::time::Duration::from_secs(180)).await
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
    daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>,
) -> Result<(), String> {
    // The daemon deletes it as every client does (`tasks::delete_task`): its
    // stack, data and own images go, its branch stays.
    let request = serde_json::json!({ "cmd": "tasks.delete", "cwd": repo, "path": path, "force": force });
    daemon.request_within(request, std::time::Duration::from_secs(180)).await.map(|_| ())
}

