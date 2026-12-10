//! What was done to a task with git. The log lives in
//! `bento_review::operations`, shared with the daemon and the CLI.

use bento_review::operations::{GitOperation, OperationStatus};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_operations(path: String) -> Result<Vec<GitOperation>, String> {
    blocking(move || Ok(bento_review::operations::list(&path))).await
}

#[tauri::command]
pub async fn git_operation_record(path: String, operation: String, status: OperationStatus, detail: String) -> Result<(), String> {
    blocking(move || bento_review::operations::record(&path, &operation, status, &detail)).await
}

#[tauri::command]
pub async fn git_operations_clear(path: String) -> Result<(), String> {
    blocking(move || bento_review::operations::clear(&path)).await
}
