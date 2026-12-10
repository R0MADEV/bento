//! Commands to edit the worktree. The logic lives in `bento_review::edit`,
//! shared with the daemon and the CLI; only opening the editor, which belongs
//! to the desktop, stays here.


use bento_review::edit;

use crate::command_error::CommandError;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

async fn blocking_command<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::runtime(e.to_string()))?
        .map_err(CommandError::git)
}

#[tauri::command]
pub async fn git_resolve_conflict(path: String, file: String, side: String) -> Result<(), String> {
    blocking(move || edit::resolve_conflict(&path, &file, &side)).await
}

#[tauri::command]
pub async fn git_add_files(path: String, files: Vec<String>) -> Result<(), CommandError> {
    blocking_command(move || edit::add_files(&path, &files)).await
}

#[tauri::command]
pub async fn git_read_file(path: String, file: String) -> Result<String, CommandError> {
    blocking_command(move || edit::read_file(&path, &file)).await
}

#[tauri::command]
pub async fn git_write_file(
    path: String,
    file: String,
    content: String,
) -> Result<(), CommandError> {
    blocking_command(move || edit::write_file(&path, &file, &content)).await
}

#[tauri::command]
pub async fn git_reset(path: String, target: String, mode: Option<String>) -> Result<(), String> {
    blocking(move || edit::reset(&path, &target, mode.as_deref())).await
}

// Which editor to open is decided in `bento_core`: the CLI opens the same one
// from its review panel, and repeating it would have each client open another.
#[tauri::command]
pub async fn open_in_editor(path: String) -> Result<(), String> {
    blocking(move || bento_core::editor::open(&path)).await
}

/// A file in conflict, hunk by hunk (`bento_review::conflicts`, diff3 included).
#[tauri::command]
pub fn conflict_hunks(content: String) -> Vec<bento_review::conflicts::ConflictSegment> {
    bento_review::conflicts::parse_hunks(&content)
}

/// The file put back together from the side chosen for each hunk.
#[tauri::command]
pub fn conflict_rebuild(segments: Vec<bento_review::conflicts::ConflictSegment>) -> String {
    bento_review::conflicts::rebuild(&segments)
}
