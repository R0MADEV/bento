//! The review commands the app exposes: checkpoints, prompts and the
//! branch context. The logic lives in `worktree` and in the shared
//! `bento-review` crate.

pub mod run;
mod worktree;

use std::path::PathBuf;

pub(crate) use worktree::{is_managed_review_worktree, set_review_worktree_writable};
use worktree::ReviewBranchContext;
pub(crate) use worktree::release_managed_context_path;
use worktree::prepare_branch_context;

#[tauri::command]
pub fn review_checkpoint_save(
    cwd: String,
    base: String,
    content: String,
    branch: Option<String>,
    commit: Option<String>,
    session_id: Option<String>,
    session_agent: Option<String>,
    // Which run this belongs to, so the saves one review makes as it goes
    // land on one entry and a later review of the same branch keeps both.
    run_id: Option<String>,
) -> Result<(), String> {
    if content.trim().is_empty() {
        return Err("empty checkpoint".into());
    }
    bento_review::checkpoints::save_checkpoint(&bento_review::checkpoints::Checkpoint {
        cwd,
        base,
        content,
        saved_at: bento_review::checkpoints::now_iso8601(),
        session_id,
        session_agent,
        branch,
        commit,
        run_id,
    })
}

#[tauri::command]
/// The review to reopen: the run named, or the newest of that branch when the
/// caller does not name one — which is all this app could ask for before it
/// could list them.
pub fn review_checkpoint_get(
    cwd: String,
    base: String,
    run_id: Option<String>,
) -> Option<bento_review::checkpoints::Checkpoint> {
    match run_id {
        Some(run) => bento_review::checkpoints::get_run(&cwd, &base, &run),
        None => bento_review::checkpoints::get_checkpoint(&cwd, &base),
    }
}

/// Whether `branch` moved on from the `commit` a saved review was made
/// against (`bento_review::checkpoints::moved_on_since`, every client's rule).
#[tauri::command]
pub fn review_moved_on(cwd: String, branch: String, commit: String) -> bool {
    bento_review::checkpoints::moved_on_since(&cwd, &branch, Some(&commit))
}

/// The terminal profiles, from the store shared with the daemon: the shell
/// picked here is the one the phone opens with.
#[tauri::command]
pub fn terminal_profiles_get() -> Vec<bento_core::profiles::Profile> {
    bento_core::profiles::list()
}

#[tauri::command]
pub fn terminal_profiles_set(profiles: Vec<bento_core::profiles::Profile>) -> Result<(), String> {
    bento_core::profiles::save(&profiles)
}

/// The Tasks panel's repositories, from the store shared with the CLI. None
/// when it was never written, so the app knows to move its old list in.
#[tauri::command]
pub fn task_repos_get() -> Option<Vec<String>> {
    bento_core::task_repos::list()
}

/// Moves the app's old lists in, the first time; says what was kept.
#[tauri::command]
pub fn task_repos_set(repos: Vec<String>) -> Result<Vec<String>, String> {
    bento_core::task_repos::save(&repos)
}

/// Adds a repo by the core's rule, as the CLI does; says what the list is now.
#[tauri::command]
pub fn task_repos_add(repo: String) -> Result<Vec<String>, String> {
    bento_core::task_repos::add(&repo, &[])
}

#[tauri::command]
pub fn task_repos_remove(repo: String) -> Result<Vec<String>, String> {
    bento_core::task_repos::remove(&repo)
}

/// The ids of a PR's comments whose thread GitHub marks resolved, by the
/// rule the CLI and the phone mark them with.
#[tauri::command]
pub async fn review_resolved_comments(cwd: String, pr: u64) -> Result<Vec<u64>, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::threads::review_threads(&cwd, pr).map(|threads| bento_review::threads::resolved_comment_ids(&threads)))
        .await
        .map_err(|e| e.to_string())?
}

/// A patch cut into its files, each with its state and counts, by the rule
/// every client lists them with (`bento_review::changes::patch_files`).
#[tauri::command]
pub fn git_patch_files(patch: String) -> Vec<bento_review::changes::PatchFile> {
    bento_review::changes::patch_files(&patch)
}

/// What a review compares against unless told otherwise, as every client
/// starts (`bento_review::branches::review_base`).
#[tauri::command]
pub async fn review_default_base(cwd: String) -> String {
    tauri::async_runtime::spawn_blocking(move || bento_review::branches::review_base(&cwd)).await.unwrap_or_default()
}

/// Which of a review's files a filter shows, and every filter's count: the
/// rule the CLI and the phone filter by too.
#[tauri::command]
pub fn review_file_filter(files: Vec<bento_review::file_filter::FilterFile>, filter: bento_review::file_filter::FileFilter) -> bento_review::file_filter::FilteredFiles {
    bento_review::file_filter::filter(&files, filter)
}

/// A review's files grouped by folder: the tree the CLI and the phone draw too.
#[tauri::command]
pub fn review_file_tree(paths: Vec<String>) -> Vec<bento_review::file_tree::TreeEntry> {
    bento_review::file_tree::tree(&paths)
}

/// A project and branch's already-reviewed files, from the store the daemon
/// and the CLI share: mark them in one client and carry on in another.
#[tauri::command]
pub fn review_viewed_get(cwd: String, base: String) -> Vec<String> {
    // `base` is the branch the desktop reviews: the key every client uses.
    bento_review::viewed::of_review(&cwd, Some(&base), None)
}

#[tauri::command]
pub fn review_viewed_set(cwd: String, base: String, paths: Vec<String>) -> Result<(), String> {
    bento_review::viewed::set_of_review(&cwd, Some(&base), None, &paths)
}

/// A PR's conversations with their resolved mark, GitHub's own: the whole
/// team sees it, unlike a note each client keeps to itself.
#[tauri::command]
pub fn review_pr_threads(cwd: String, pr: u64) -> Result<serde_json::Value, String> {
    bento_review::threads::review_threads(&cwd, pr)
}

/// Resolves a comment's conversation, or reopens it. By the comment, which
/// is what the panel knows: GitHub resolves threads, not comments.
#[tauri::command]
pub fn review_pr_thread_resolve(cwd: String, pr: u64, comment_id: u64, resolved: bool) -> Result<(), String> {
    let threads = bento_review::threads::review_threads(&cwd, pr)?;
    let thread = bento_review::threads::thread_of(&threads, comment_id)
        .ok_or_else(|| "ese comentario no está en ningún hilo".to_string())?;
    bento_review::threads::set_thread_resolved(&cwd, &thread, resolved)
}

#[tauri::command]
pub fn review_checkpoints_list(cwd: String) -> Vec<bento_review::checkpoints::CheckpointMeta> {
    bento_review::checkpoints::list_checkpoint_metas(&cwd)
}

/// Naming the run is what makes this reach a review saved today: every client
/// stamps one, and without it only the runless entry was ever removed.
#[tauri::command]
pub fn review_checkpoint_delete(cwd: String, base: String, run_id: Option<String>) -> Result<(), String> {
    bento_review::checkpoints::delete_checkpoint(&cwd, &base, run_id.as_deref())
}

/// The review's document, with who failed and who the talk carries on with.
/// It all lives in `bento_review::report`, shared with the daemon and the CLI.
#[tauri::command]
pub fn review_build_document(
    meta: bento_review::report::ReviewDocumentMeta,
    runs: Vec<bento_review::report::ReviewRun>,
) -> String {
    bento_review::report::build_document(&meta, &runs)
}

#[tauri::command]
pub fn review_follow_up_session(
    runs: Vec<bento_review::report::ReviewRun>,
    count: usize,
) -> bento_review::report::FollowUpSession {
    bento_review::report::follow_up_session(&runs, count)
}

/// The first thing the agent reads: where the change comes from and which
/// files it touches.
#[tauri::command]
pub fn review_build_overview(input: bento_review::report::OverviewInput) -> String {
    bento_review::report::build_overview(&input)
}

/// Whether an agent failure deserves a retry. The list of transient failures
/// was duplicated in TypeScript and had already drifted.
#[tauri::command]
pub fn review_is_retryable(message: String) -> bool {
    bento_review::agents::is_retryable(&message)
}


#[tauri::command]
pub async fn review_branch_context_prepare(
    repo_path: String,
    reference: String,
    commit: Option<String>,
) -> Result<ReviewBranchContext, String> {
    tokio::task::spawn_blocking(move || {
        prepare_branch_context(&repo_path, &reference, commit.as_deref(), false)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn review_branch_context_update(
    repo_path: String,
    reference: String,
) -> Result<ReviewBranchContext, String> {
    tokio::task::spawn_blocking(move || prepare_branch_context(&repo_path, &reference, None, false))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn review_branch_context_check(
    repo_path: String,
    reference: String,
    commit: String,
) -> Result<ReviewBranchContext, String> {
    tokio::task::spawn_blocking(move || {
        prepare_branch_context(&repo_path, &reference, Some(&commit), true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn review_branch_context_release(
    path: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || release_managed_context_path(&PathBuf::from(path)))
        .await
        .map_err(|error| error.to_string())?
}
