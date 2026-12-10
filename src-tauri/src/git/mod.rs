//! The Tasks panel's git commands. The logic lives in `bento_review`, shared
//! with the daemon and the CLI; only the wrappers and what belongs to the
//! desktop stay here (resolving PATH by hand, because a GUI app on macOS
//! does not inherit the shell's).


pub(crate) mod worktree;
pub(crate) mod branches;
pub(crate) mod status;
pub(crate) mod backup;
pub(crate) mod commit;
pub(crate) mod log;
pub(crate) mod operations;
pub(crate) mod pr;
pub(crate) mod sync;
pub(crate) mod rebase;
pub(crate) mod recommend;
pub(crate) mod edit;

/// A GUI app on macOS does not inherit the shell's PATH, so finding a binary
/// means asking a login shell.

#[tauri::command]
pub async fn git_current_branch(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::vcs::current_branch(&path))
        .await
        .map_err(|e| e.to_string())?
}
