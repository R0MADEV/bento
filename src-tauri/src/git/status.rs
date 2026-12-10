//! Status and diff commands. The logic lives in `bento_review::status`,
//! shared with the daemon and the CLI.

pub use bento_review::status::{GitStatus, RewritePreflight};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_status(path: String) -> Result<GitStatus, String> {
    blocking(move || bento_review::status::status(&path)).await
}

#[tauri::command]
pub async fn git_rewrite_preflight(path: String, base: String) -> Result<RewritePreflight, String> {
    blocking(move || bento_review::status::rewrite_preflight(&path, &base)).await
}

#[tauri::command]
pub async fn git_diff(path: String) -> Result<String, String> {
    blocking(move || bento_review::status::worktree_diff(&path)).await
}

/// A worktree's patch and `git status` as its changed files: each one's part
/// of the patch, its state and its counts (`bento_review::changes`, the rule
/// the CLI lists them with too).
#[tauri::command]
pub fn git_changed_files_of(patch: String, porcelain: String) -> Vec<bento_review::changes::WorktreeChange> {
    bento_review::changes::changed_files(&patch, &porcelain)
}

/// Which badges a task's row carries, by the rule the CLI applies too
/// (`bento_review::task_badges`); the app only words and paints them.
#[tauri::command]
pub fn task_badges(facts: bento_review::task_badges::TaskFacts) -> Vec<bento_review::task_badges::TaskBadge> {
    bento_review::task_badges::task_badges(&facts)
}

/// Which tasks match the list's filter, as indices into `tasks` (each its
/// branch and path), by the rule the CLI filters with too.
#[tauri::command]
pub fn task_filter(tasks: Vec<(Option<String>, String)>, query: String) -> Vec<usize> {
    let mut matching = Vec::new();
    for (index, (branch, path)) in tasks.iter().enumerate() {
        if !bento_review::task_badges::matches_filter(branch.as_deref(), path, &query) {
            continue;
        }
        matching.push(index);
    }
    matching
}

/// The clean / up-to-date bars under the task list. `tasks` is each one's
/// (changes, commits behind its base).
#[tauri::command]
pub fn task_progress(tasks: Vec<(u32, u32)>) -> bento_review::task_badges::TaskProgress {
    bento_review::task_badges::task_progress(&tasks)
}

#[tauri::command]
pub async fn git_branch_diff(path: String, base: String) -> Result<String, String> {
    blocking(move || bento_review::status::branch_diff(&path, &base)).await
}

#[tauri::command]
pub async fn git_review_worktree_diff(path: String, base: String) -> Result<String, String> {
    blocking(move || bento_review::status::review_worktree_diff(&path, &base)).await
}

/// The files left in conflict. Which porcelain codes count is up to
/// `bento_review::status`, which is also where the rebase's list comes from.
#[tauri::command]
pub async fn git_conflicted_files(path: String) -> Result<Vec<String>, String> {
    blocking(move || bento_review::status::conflicted_files(&path)).await
}
