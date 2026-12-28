//! The review commands the app exposes: checkpoints and prompts. The logic
//! lives in the shared `bento-review` crate.

pub mod diff_files;
pub mod run;
pub mod runs;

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
#[tauri::command(async)]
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

/// Whether `cwd` is a git repository: Review opened elsewhere starts on a
/// registered project instead of on a folder with nothing to review.
#[tauri::command(async)]
pub fn review_is_repo(cwd: String) -> bool {
    bento_review::branches::is_git_repo(&cwd)
}

/// The Tasks panel's repositories, from the store shared with the CLI. None
/// when it was never written, so the app knows to move its old list in.
#[tauri::command]
pub fn task_repos_get() -> Option<Vec<String>> {
    bento_core::task_repos::list()
}

/// Moves the app's old lists in, the first time; says what the list is, which
/// is someone else's when another client wrote it first.
#[tauri::command]
pub fn task_repos_set(repos: Vec<String>) -> Result<Vec<String>, String> {
    bento_core::task_repos::move_in(&repos)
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

/// Which of a review's files a filter and the search show, and every
/// filter's count over what the search finds: the rule the CLI and the phone
/// filter by too.
#[tauri::command]
pub fn review_file_filter(files: Vec<bento_review::file_filter::FilterFile>, filter: bento_review::file_filter::FileFilter, search: Option<String>) -> bento_review::file_filter::FilteredFiles {
    bento_review::file_filter::filter(&files, filter, search.as_deref().unwrap_or_default())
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
#[tauri::command(async)]
pub fn review_pr_threads(cwd: String, pr: u64) -> Result<serde_json::Value, String> {
    bento_review::threads::review_threads(&cwd, pr)
}

/// Resolves a comment's conversation, or reopens it. By the comment, which
/// is what the panel knows: GitHub resolves threads, not comments.
#[tauri::command(async)]
pub fn review_pr_thread_resolve(cwd: String, pr: u64, comment_id: u64, resolved: bool) -> Result<(), String> {
    let threads = bento_review::threads::review_threads(&cwd, pr)?;
    let thread = bento_review::threads::thread_of(&threads, comment_id)
        .ok_or_else(|| "ese comentario no está en ningún hilo".to_string())?;
    bento_review::threads::set_thread_resolved(&cwd, &thread, resolved)
}

#[tauri::command(async)]
pub fn review_checkpoints_list(cwd: String) -> Vec<bento_review::checkpoints::CheckpointMeta> {
    bento_review::checkpoints::list_checkpoint_metas(&cwd)
}

/// Naming the run is what makes this reach a review saved today: every client
/// stamps one, and without it only the runless entry was ever removed.
#[tauri::command(async)]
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


/// What was last said about `branch` before reviewing it, from any client.
/// Running a review is what keeps it (`bento_review::author_context`).
#[tauri::command]
pub fn review_context_get(cwd: String, branch: String) -> String {
    bento_review::author_context::of_review(&cwd, Some(&branch))
}

/// The settings of the project `folder` is in, from the store every client
/// reads (`bento_review::project_settings`).
#[tauri::command]
pub fn project_settings_get(folder: String) -> bento_review::project_settings::ProjectSettings {
    bento_review::project_settings::load(&folder)
}

#[tauri::command]
pub fn project_settings_set(folder: String, settings: bento_review::project_settings::ProjectSettings) -> Result<(), String> {
    bento_review::project_settings::save(&folder, &settings)
}

// The rules Bento writes into every task's and review's worktree for its
// agents (`bento_review::rules`), edited from the Rules panel. `folder` is the
// project whose own rules these are; none, the global ones every project gets.

#[tauri::command]
pub fn rules_list(folder: Option<String>) -> Vec<String> {
    bento_review::rules::list(folder.as_deref())
}

#[tauri::command]
pub fn rules_get(folder: Option<String>, name: String) -> Result<String, String> {
    bento_review::rules::read(folder.as_deref(), &name)
}

#[tauri::command]
pub fn rules_save(folder: Option<String>, name: String, content: String) -> Result<(), String> {
    bento_review::rules::save(folder.as_deref(), &name, &content)
}

#[tauri::command]
pub fn rules_delete(folder: Option<String>, name: String) -> Result<(), String> {
    bento_review::rules::delete(folder.as_deref(), &name)
}

/// Everything the Rules panel paints (`bento_review::rules::tree`): every
/// project with all its rules; `folder`, the session's, marks its own.
#[tauri::command]
pub fn rules_tree(folder: Option<String>) -> bento_review::rules::Tree {
    bento_review::rules::tree(folder.as_deref())
}

#[tauri::command]
pub fn rules_choose(folder: String, kind: bento_review::rules::Kind, name: String, chosen: bool) -> Result<bento_review::rules::RuleSets, String> {
    bento_review::rules::choose(&folder, kind, &name, chosen)
}

/// The project's task rules written again into its open tasks: how many, and
/// whether Codex's limit was passed in any.
#[tauri::command]
pub fn rules_apply_open(folder: String) -> Result<serde_json::Value, String> {
    let results = bento_review::rules::apply_open_tasks(&folder);
    if let Some((path, Err(error))) = results.iter().find(|(_, result)| result.is_err()) {
        return Err(format!("{path}: {error}"));
    }
    let over_limit = results.iter().any(|(_, result)| matches!(result, Ok(applied) if applied.codex_over_limit));
    Ok(serde_json::json!({ "count": results.len(), "codexOverLimit": over_limit }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_git_is_not_a_repository_to_review() {
        let folder = std::env::temp_dir().join(format!("bento-not-a-repo-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(!review_is_repo(folder.to_string_lossy().to_string()));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
