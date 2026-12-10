//! Jira for the desktop: thin commands over `bento_jira`, the same accounts,
//! calls and rules the CLI uses. The panel only paints what they return.

use bento_jira::account::{self, Account};
use bento_jira::board::{self, AgileBoard, AgileColumn, Assignee, BoardLane};
use bento_jira::client::{self, BulkReport, LaneTarget, NewIssue, TaskIssue};
use bento_jira::detail::{Comment, IssueDetail};
use bento_jira::issue::Issue;
use bento_jira::transition::{self, Transition};

/// Jira's wiki markup as markdown, as the CLI and the phone read it
/// (`bento_jira::wiki`).
#[tauri::command]
pub fn jira_wiki_markdown(wiki: String) -> String {
    bento_jira::wiki::to_markdown(&wiki)
}

#[tauri::command]
pub fn jira_accounts_get() -> Result<Vec<Account>, String> {
    account::list()
}

#[tauri::command]
pub fn jira_account_set(site: String, email: String, token: String) -> Result<Account, String> {
    account::set(&site, &email, &token)
}

#[tauri::command]
pub fn jira_account_delete(id: String) -> Result<(), String> {
    account::delete(&id)
}

#[tauri::command]
/// No query is the account's open issues (`client::query_or_mine`).
pub async fn jira_search(account_id: String, jql: Option<String>) -> Result<Vec<Issue>, String> {
    client::client_for(&account_id)?.search(client::query_or_mine(jql.as_deref())).await
}

#[tauri::command]
pub async fn jira_issue_detail(account_id: String, key: String) -> Result<IssueDetail, String> {
    client::client_for(&account_id)?.detail(&key).await
}

#[tauri::command]
pub async fn jira_comments(account_id: String, key: String) -> Result<Vec<Comment>, String> {
    client::client_for(&account_id)?.comments(&key).await
}

#[tauri::command]
pub async fn jira_add_comment(account_id: String, key: String, body: String) -> Result<(), String> {
    client::client_for(&account_id)?.add_comment(&key, &body).await
}

#[tauri::command]
pub async fn jira_set_description(account_id: String, key: String, description: String) -> Result<(), String> {
    client::client_for(&account_id)?.set_description(&key, &description).await
}

#[tauri::command]
pub async fn jira_set_estimate(account_id: String, key: String, estimate: String) -> Result<(), String> {
    client::client_for(&account_id)?.set_estimate(&key, &estimate).await
}

/// The transitions worth offering: those leading away from `current_status`.
#[tauri::command]
pub async fn jira_transitions(account_id: String, key: String, current_status: String) -> Result<Vec<Transition>, String> {
    let all = client::client_for(&account_id)?.transitions(&key).await?;
    Ok(transition::offered(&all, &current_status))
}

#[tauri::command]
pub async fn jira_apply_transition(account_id: String, key: String, transition_id: String) -> Result<(), String> {
    client::client_for(&account_id)?.apply_transition(&key, &transition_id).await
}

#[tauri::command]
pub async fn jira_move_to_lane(account_id: String, key: String, lane: LaneTarget, columns: Vec<AgileColumn>) -> Result<(), String> {
    client::client_for(&account_id)?.move_to_lane(&key, &lane, &columns).await
}

#[tauri::command]
pub async fn jira_create(account_id: String, issue: NewIssue) -> Result<String, String> {
    client::client_for(&account_id)?.create(&issue).await
}

#[tauri::command]
pub async fn jira_create_bulk(account_id: String, issue: NewIssue, lines: String) -> Result<BulkReport, String> {
    client::client_for(&account_id)?.create_bulk(&issue, &lines).await
}

#[tauri::command]
pub async fn jira_boards(account_id: String, filter: String) -> Result<Vec<AgileBoard>, String> {
    client::client_for(&account_id)?.boards(&filter).await
}

#[tauri::command]
pub async fn jira_board_columns(account_id: String, board_id: u64) -> Result<Vec<AgileColumn>, String> {
    client::client_for(&account_id)?.board_columns(board_id).await
}

#[tauri::command]
pub async fn jira_board_issues(account_id: String, board_id: u64) -> Result<Vec<Issue>, String> {
    client::client_for(&account_id)?.board_issues(board_id).await
}

/// The board as drawn: lanes of the issues of `assignee` (all when empty).
#[tauri::command]
pub fn jira_board_view(issues: Vec<Issue>, columns: Vec<AgileColumn>, assignee: String) -> Vec<BoardLane> {
    board::board_view(&issues, &columns, &assignee)
}

#[tauri::command]
pub fn jira_assignees(issues: Vec<Issue>) -> Vec<Assignee> {
    board::assignees(&issues)
}

/// The account every client opens on, out of `accounts` (`bento_jira::choice::opening`).
#[tauri::command]
pub fn jira_opening_account(accounts: Vec<String>) -> Option<String> {
    let mut ids = Vec::new();
    for account in &accounts {
        ids.push(account.as_str());
    }
    bento_jira::choice::opening(&ids).map(str::to_string)
}

#[tauri::command]
pub fn jira_chosen_board(account_id: String) -> Option<AgileBoard> {
    bento_jira::choice::board(&account_id)
}

#[tauri::command]
pub fn jira_choose(account_id: String, board: Option<AgileBoard>) -> Result<(), String> {
    bento_jira::choice::choose(&account_id, board.as_ref())
}

#[tauri::command]
pub fn jira_browse_url(account_id: String, key: String) -> Result<String, String> {
    Ok(client::client_for(&account_id)?.browse_url(&key))
}

/// An image of the account (attachment, avatar) as a data URL; only URLs on
/// its own site get its credentials.
#[tauri::command]
pub async fn jira_data_url(account_id: String, url: String) -> Result<String, String> {
    client::client_for(&account_id)?.data_url(&url).await
}

/// The issue a task's branch names, from the first account that knows it.
#[tauri::command]
pub async fn jira_task_issue(branch: String) -> Option<TaskIssue> {
    client::find_task_issue(&branch).await
}
