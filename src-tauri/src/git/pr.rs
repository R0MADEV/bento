//! Pull request commands. The logic lives in `bento_review::pr`, shared
//! with the daemon and the CLI.

pub use bento_review::pr::{ChecksReport, PrStatus};

/// Every `gh` call blocks, so they all go to the blocking pool. One helper
/// instead of the same `spawn_blocking` + double `map_err` in each.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_pr_status(path: String) -> Result<Option<PrStatus>, String> {
    blocking(move || bento_review::pr::status(&path)).await
}

#[tauri::command]
pub async fn gh_pr_view_branch(
    path: String,
    branch: String,
) -> Result<Option<serde_json::Value>, String> {
    blocking(move || bento_review::pr::view_branch(&path, &branch)).await
}

/// How a PR's checks are going. The rule lives in `bento_review::pr`, shared
/// by the panel, the TUI and the daemon: there used to be three different ones
/// and the same PR looked three different ways.
#[tauri::command]
pub fn gh_pr_check_report(checks: Vec<bento_review::pr::PrCheck>) -> ChecksReport {
    bento_review::pr::checks_report(&checks)
}

#[tauri::command]
pub async fn gh_pr_diff_number(path: String, pr_number: u64) -> Result<String, String> {
    blocking(move || Ok(bento_review::pr::diff(&path, pr_number).unwrap_or_default())).await
}

// The PR's thread as every client shows it (`bento_review::pr_discussion`).
#[tauri::command]
pub async fn gh_pr_conversation(path: String, pr_number: u64) -> Result<Vec<bento_review::pr_discussion::DiscussionEntry>, String> {
    blocking(move || bento_review::pr_discussion::conversation(&path, pr_number)).await
}

// Posts a comment on the PR conversation and returns its URL.
#[tauri::command]
pub async fn gh_pr_comment(path: String, branch: String, body: String) -> Result<String, String> {
    blocking(move || {
        let pr = match known_number(&branch) {
            Some(number) => number,
            None => bento_review::pr::number_for_branch(&path, &branch)?,
        };
        bento_review::pr::add_comment(&path, pr, &body)
    })
    .await
}

/// The PR's number when the panel sent it instead of a branch: asking GitHub
/// for the branch's number again cost about a second per comment.
fn known_number(identifier: &str) -> Option<u64> {
    identifier.trim().parse().ok()
}

// Posts an inline review comment on a specific file+line.
#[tauri::command]
pub async fn gh_pr_inline_comment(
    path: String,
    pr_number: u64,
    file: String,
    line: u64,
    start_line: Option<u64>,
    body: String,
) -> Result<String, String> {
    // Anchored to the PR's own last commit (`bento_review::pr_comment`).
    blocking(move || bento_review::pr_comment::add_line_comment(&path, pr_number, &file, line, start_line, &body)).await
}

// Open pull requests for the repo.
#[tauri::command]
pub async fn gh_pr_list_open(path: String) -> Result<serde_json::Value, String> {
    blocking(move || {
        let json = bento_review::pr::list_open(&path)?;
        serde_json::from_str(&json).map_err(|e| e.to_string())
    })
    .await
}

// Edits an existing inline review comment. `pr_number` is what scopes the edit
// to this PR: without it a comment id from an unrelated PR in the same repo
// would be edited just as happily.
#[tauri::command]
pub async fn gh_pr_update_comment(path: String, pr_number: u64, comment_id: u64, body: String) -> Result<(), String> {
    blocking(move || bento_review::pr::update_review_comment(&path, pr_number, comment_id, &body)).await
}

// Deletes an inline review comment (scoped to the PR, see above).
#[tauri::command]
pub async fn gh_pr_delete_comment(path: String, pr_number: u64, comment_id: u64) -> Result<(), String> {
    blocking(move || bento_review::pr::delete_review_comment(&path, pr_number, comment_id)).await
}

// Replies to an inline review comment thread (scoped to the PR, see above).
#[tauri::command]
pub async fn gh_pr_reply_comment(path: String, pr_number: u64, comment_id: u64, body: String) -> Result<String, String> {
    blocking(move || bento_review::pr::reply_review_comment(&path, pr_number, comment_id, &body)).await
}

// Every inline review comment on a PR.
#[tauri::command]
pub async fn gh_pr_list_comments(path: String, pr_number: u64) -> Result<serde_json::Value, String> {
    blocking(move || bento_review::pr::list_review_comments(&path, pr_number)).await
}

// Submits a pull request review (APPROVE / REQUEST_CHANGES / COMMENT).
#[tauri::command]
pub async fn gh_pr_submit_review(path: String, pr_number: u64, event: String, body: String) -> Result<String, String> {
    blocking(move || bento_review::pr::submit_review(&path, pr_number, &event, &body)).await
}

#[tauri::command]
pub async fn git_create_pr(path: String, base: String) -> Result<String, String> {
    blocking(move || bento_review::pr::create(&path, &base)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panel already sends the PR's number when it knows it: asking
    /// GitHub for the branch's number again cost about a second per comment.
    #[test]
    fn a_numeric_identifier_is_the_pr_number_itself() {
        assert_eq!(known_number("123"), Some(123));
        assert_eq!(known_number(" 42 "), Some(42));
        assert_eq!(known_number("feat/login"), None);
        assert_eq!(known_number(""), None);
    }
}
