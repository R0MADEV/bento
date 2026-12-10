//! Commit recommendation commands. The logic lives in
//! `bento_review::recommend`, shared with the daemon and the CLI.

pub use bento_review::recommend::{CommitRecommendation, FixupTarget};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_recommend_commits(
    path: String,
    base: String,
    files: Vec<String>,
) -> Result<Vec<CommitRecommendation>, String> {
    blocking(move || bento_review::recommend::recommend_commits(&path, &base, &files)).await
}

#[tauri::command]
pub async fn git_blame_recommend(
    path: String,
    base: String,
    patch: String,
) -> Result<Vec<CommitRecommendation>, String> {
    blocking(move || bento_review::recommend::blame_recommend(&path, &base, &patch)).await
}

/// Which of the task's commits the incoming change fits best. Gathers the three
/// signals at once: the panel used to ask for the log, both recommendations and
/// each commit's files separately, and combine them itself.
#[tauri::command]
pub async fn git_fixup_targets(
    path: String,
    base: String,
    patch: String,
    files: Option<Vec<String>>,
) -> Result<Vec<FixupTarget>, String> {
    blocking(move || bento_review::recommend::fixup_targets(&path, &base, &patch, files.as_deref())).await
}
