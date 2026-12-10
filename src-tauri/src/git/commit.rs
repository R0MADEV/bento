//! The commit commands. The logic lives in `bento_review::commit`, shared
//! by the panel, the daemon and the CLI.

use bento_review::commit;

#[tauri::command]
pub async fn git_commit(
    path: String,
    message: String,
    amend: Option<bool>,
    files: Option<Vec<String>>,
    patch: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        commit::commit(
            &path,
            &message,
            amend.unwrap_or(false),
            files.as_deref(),
            patch.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_fixup(
    path: String,
    target: String,
    base: String,
    files: Option<Vec<String>>,
    patch: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        commit::fixup(&path, &target, &base, files.as_deref(), patch.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_branch_rename(path: String, new_name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || commit::branch_rename(&path, &new_name))
        .await
        .map_err(|e| e.to_string())?
}

/// The patch with only what was picked: the files checked whole and, from
/// the rest, the loose hunks. It lives next to what applies it
/// (`apply_selected_patch`, which uses `--unidiff-zero` precisely because the
/// hunks go as they are): building it in one language and applying it in
/// another was half a rule on each side.
#[tauri::command]
pub async fn git_build_patch(
    diff: String,
    whole_files: Vec<String>,
    selected_hunks: std::collections::HashMap<String, Vec<usize>>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(bento_review::diff::build_selected_patch(&diff, &whole_files, &selected_hunks))
    })
    .await
    .map_err(|e: tauri::Error| e.to_string())?
}

/// A diff file split into header and hunks, to draw it with one checkbox per
/// hunk. The same code that later builds the patch splits it: if each side
/// counted hunks its own way, you would check one and commit another.
#[tauri::command]
pub fn git_parse_file_patch(chunk: String) -> bento_review::diff::FilePatch {
    bento_review::diff::parse_file_patch(&chunk)
}

/// A patch as numbered lines, counted by the core like every other client's.
#[tauri::command]
pub fn git_diff_lines(patch: String) -> Vec<bento_review::diff_lines::DiffLine> {
    bento_review::diff_lines::diff_lines(&patch)
}

/// A patch in two columns (old | new) with each side's real line numbers. The
/// CLI and the phone page draw from the same rows, so a line number — what a
/// review comment is anchored to — is the same in every client.
#[tauri::command]
pub fn git_diff_split_rows(patch: String) -> Vec<bento_review::diff_lines::SplitRow> {
    use bento_review::diff_lines::{diff_lines, split_rows};
    split_rows(diff_lines(&patch))
}
