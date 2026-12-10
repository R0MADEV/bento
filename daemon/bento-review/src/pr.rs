//! Pull-request operations through the `gh` CLI, shared by the desktop app,
//! the daemon's phone remote and the CLI. GitHub has two kinds of comment and
//! they live at different endpoints: *issue* comments (the PR conversation)
//! and *review* comments (inline, anchored to a file and line). Both families
//! are here, named for what they are — the two codebases each implemented one
//! of them under the same name, which is exactly how they drifted apart.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::vcs::{current_branch, gh_cmd, git_cmd, is_safe_branch};

/// GitHub rejects comment bodies past this; check locally so an oversized
/// paste fails fast with a clear message instead of a raw API error.
pub const MAX_BODY_BYTES: usize = 65_536;

fn check_body(body: &str) -> Result<(), String> {
    if body.len() > MAX_BODY_BYTES {
        return Err("comment body exceeds maximum length".into());
    }
    Ok(())
}

fn check_commit_sha(sha: &str) -> Result<(), String> {
    let is_valid = !sha.is_empty() && sha.len() <= 40 && sha.chars().all(|c| c.is_ascii_hexdigit());
    if !is_valid {
        return Err(format!("invalid commit SHA: {sha}"));
    }
    Ok(())
}

/// Maps a client-supplied review event onto GitHub's three, defaulting to the
/// harmless one — client input never reaches the API verbatim.
fn review_event(event: &str) -> &'static str {
    // Hyphen or underscore: the CLI's help spells it
    // `request-changes`, and so it ended up as a comment that said nothing.
    match event.to_uppercase().replace('-', "_").as_str() {
        "APPROVE" => "APPROVE",
        "REQUEST_CHANGES" => "REQUEST_CHANGES",
        _ => "COMMENT",
    }
}

/// Compares a comment's `issue_url` against the PR the client claims to be
/// editing, so a valid request for one PR can't edit or delete a comment on
/// an unrelated issue/PR in the same repo.
fn issue_url_matches_pr(issue_url: &str, pr: u64) -> bool {
    issue_url.trim().ends_with(&format!("/issues/{pr}"))
}

/// Same check for inline review comments, which carry `pull_request_url`.
fn pull_url_matches_pr(pull_request_url: &str, pr: u64) -> bool {
    pull_request_url.trim().ends_with(&format!("/pulls/{pr}"))
}

fn ensure_belongs_to_pr(cwd: &str, endpoint: &str, field: &str, pr: u64, matches: fn(&str, u64) -> bool) -> Result<(), String> {
    let url = gh_cmd(cwd, &["api", endpoint, "--jq", &format!(".{field}")])?;
    if matches(&url, pr) {
        return Ok(());
    }
    Err("comment does not belong to pr".into())
}

fn issue_comment_endpoint(id: u64) -> String {
    format!("repos/{{owner}}/{{repo}}/issues/comments/{id}")
}

fn review_comment_endpoint(id: u64) -> String {
    format!("repos/{{owner}}/{{repo}}/pulls/comments/{id}")
}

pub(crate) fn gh_json(cwd: &str, args: &[&str]) -> Result<Value, String> {
    let out = gh_cmd(cwd, args)?;
    serde_json::from_str(&out).map_err(|e| e.to_string())
}

// ── The PR itself ─────────────────────────────────────────────────────────────

/// Open PRs, newest 30. The JSON is returned as text so callers can forward it
/// straight to their own client without a parse/serialize round-trip.
pub fn list_open(cwd: &str) -> Result<String, String> {
    gh_cmd(cwd, &[
        "pr", "list", "--state", "open", "--limit", "30",
        "--json", "number,title,url,author,headRefName,baseRefName",
    ])
    .map_err(|error| explain_gh_error(&error, active_account(cwd).as_deref()))
}

/// The GitHub account `gh` is working with right now. It's global: it
/// doesn't change with the folder, even though git does, and that mismatch is
/// exactly what breaks the listing in a repo from another organisation.
pub(crate) fn active_account(cwd: &str) -> Option<String> {
    // `--active` instead of reading the whole list: with two accounts, the
    // active one isn't the first that shows up, it's the one marked as such.
    let status = gh_cmd(cwd, &["auth", "status", "--active"]).ok()?;
    account_in(&status)
}

/// The account named by a `gh auth status --active`.
fn account_in(status: &str) -> Option<String> {
    let line = status.lines().find(|l| l.contains("Logged in to"))?;
    line.split("account ").nth(1)?.split_whitespace().next().map(str::to_string)
}

/// What `gh` says when the remote isn't a GitHub repository you have access
/// to, in something readable. Everything else passes through as-is:
/// over-translating hides the real problem.
pub(crate) fn explain_gh_error(error: &str, account: Option<&str>) -> String {
    // GitHub won't let you judge your own work, and says so with a 422 and an
    // English sentence in the middle of the dump. Commenting is allowed, which
    // is why only approving and requesting changes failed.
    if error.contains("your own pull request") {
        return match account {
            Some(user) => format!("GitHub no deja aprobar ni pedir cambios en un PR tuyo, y lo abriste con {user}"),
            None => "GitHub no deja aprobar ni pedir cambios en un PR tuyo".to_string(),
        };
    }
    let Some(rest) = error.split("Could not resolve to a Repository with the name ").nth(1) else {
        return error.to_string();
    };
    let name = rest.trim_start_matches('\'').split('\'').next().unwrap_or("").trim();
    // With the account up front, the usual case is self-evident: `gh` is global
    // and two accounts step on each other when jumping between projects.
    match account {
        Some(user) => format!(
            "GitHub no encuentra {name} con la cuenta {user}: cámbiala con `gh auth switch` si el repo es de otra"
        ),
        None => format!("GitHub no encuentra {name}: si el remoto no es de GitHub, o gh no tiene acceso, aquí no hay PRs"),
    }
}

/// A CI check as `statusCheckRollup` returns it: GitHub mixes two different
/// shapes there (checks and commit statuses), hence almost everything being
/// optional.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct PrCheck {
    pub name: Option<String>,
    pub context: Option<String>,
    pub conclusion: Option<String>,
    pub state: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct PrStatus {
    pub state: String,
    pub title: String,
    pub url: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub number: u64,
    pub base_ref_name: Option<String>,
    pub is_draft: Option<bool>,
    pub mergeable: Option<String>,
    pub review_decision: Option<String>,
    #[serde(default)]
    pub status_check_rollup: Vec<PrCheck>,
    /// How those checks are doing: computed here, not sent by GitHub, so it comes
    /// in empty when reading the JSON and `status()` fills it in.
    #[serde(default)]
    pub checks: ChecksReport,
}

/// How a check is doing. GitHub mixes three ways of saying it: a finished
/// check's result is in `conclusion`, a commit status's in `state` and a
/// running one's in `status`, so they're read in that order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "lowercase")]
pub enum CheckVerdict {
    Failed,
    Pending,
    #[default]
    Passed,
}

/// What really blocks: a check that failed or asks for action. An
/// `action_required` isn't a "pass": GitHub won't let you merge with it.
const FAILED: [&str; 6] = [
    "FAILURE",
    "ERROR",
    "TIMED_OUT",
    "CANCELLED",
    "ACTION_REQUIRED",
    "STARTUP_FAILURE",
];

const PENDING: [&str; 6] = [
    "PENDING",
    "QUEUED",
    "IN_PROGRESS",
    "WAITING",
    "EXPECTED",
    "REQUESTED",
];

/// The first non-blank of conclusion, state and status, in that order.
fn first_signal(check: &PrCheck) -> String {
    for field in [&check.conclusion, &check.state, &check.status] {
        let Some(value) = field else { continue };
        if value.trim().is_empty() {
            continue;
        }
        return value.clone();
    }
    String::new()
}

pub fn check_verdict(check: &PrCheck) -> CheckVerdict {
    let signal = first_signal(check).to_uppercase();
    let has_failed = FAILED.iter().any(|needle| signal.contains(needle));
    if has_failed {
        return CheckVerdict::Failed;
    }
    let is_pending = PENDING.iter().any(|needle| signal.contains(needle));
    if is_pending {
        return CheckVerdict::Pending;
    }
    // Anything unrecognised (SUCCESS, NEUTRAL, SKIPPED, empty) doesn't block:
    // better not to show a warning than to make one up.
    CheckVerdict::Passed
}

/// How a PR's checks are doing: one by one and overall.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct ChecksReport {
    /// One verdict per check, in the order they arrived.
    pub verdicts: Vec<CheckVerdict>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub failed: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub pending: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u32,
}

pub fn checks_report(checks: &[PrCheck]) -> ChecksReport {
    let verdicts: Vec<CheckVerdict> = checks.iter().map(check_verdict).collect();
    ChecksReport {
        failed: verdicts.iter().filter(|v| **v == CheckVerdict::Failed).count() as u32,
        pending: verdicts.iter().filter(|v| **v == CheckVerdict::Pending).count() as u32,
        total: verdicts.len() as u32,
        verdicts,
    }
}

const STATUS_FIELDS: &str =
    "state,title,url,number,baseRefName,isDraft,mergeable,reviewDecision,statusCheckRollup";

/// The current branch's PR, or `None` if there is none or `gh` is missing:
/// having no PR is normal, not an error.
pub fn status(cwd: &str) -> Result<Option<PrStatus>, String> {
    let Ok(out) = gh_cmd(cwd, &["pr", "view", "--json", STATUS_FIELDS]) else {
        return Ok(None);
    };
    if out.trim().is_empty() {
        return Ok(None);
    }
    let mut status = serde_json::from_str::<PrStatus>(&out).map_err(|e| e.to_string())?;
    status.checks = checks_report(&status.status_check_rollup);
    Ok(Some(status))
}

/// Any branch's PR, raw. Same as `status`: no PR, `None`.
pub fn view_branch(cwd: &str, branch: &str) -> Result<Option<Value>, String> {
    if !is_safe_branch(branch) {
        return Err(format!("unsafe branch: {branch}"));
    }
    let fields = "number,title,url,body,state,mergedAt,statusCheckRollup,reviewDecision";
    let Ok(out) = gh_cmd(cwd, &["pr", "view", branch, "--json", fields]) else {
        return Ok(None);
    };
    if out.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str::<Value>(&out)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Opens the PR. If `gh` can't (no session, no remote), returns the compare
/// URL to open in the browser instead of leaving you with nothing.
pub fn create(cwd: &str, base: &str) -> Result<String, String> {
    if !is_safe_branch(base) {
        return Err(format!("unsafe base branch: {base}"));
    }
    let failure = match gh_cmd(cwd, &["pr", "create", "--fill", "--base", base]) {
        Ok(out) => return Ok(out.trim().to_string()),
        Err(error) => error,
    };
    let remote = git_cmd(cwd, &["remote", "get-url", "origin"]).unwrap_or_default();
    let remote = remote.trim().trim_end_matches(".git");
    let branch = current_branch(cwd).unwrap_or_default();
    if remote.is_empty() || branch.is_empty() {
        return Err(failure);
    }
    Ok(format!("{remote}/compare/{base}...{branch}?expand=1"))
}

pub fn diff(cwd: &str, pr: u64) -> Result<String, String> {
    gh_cmd(cwd, &["pr", "diff", &pr.to_string(), "--color=never"])
}

/// The PR number for a branch, for callers that only know the branch.
pub fn number_for_branch(cwd: &str, branch: &str) -> Result<u64, String> {
    if !crate::vcs::is_safe_branch(branch) {
        return Err(format!("unsafe branch: {branch}"));
    }
    gh_cmd(cwd, &["pr", "view", branch, "--json", "number", "--jq", ".number"])?
        .trim()
        .parse()
        .map_err(|_| "no PR for branch".to_string())
}

/// The PR conversation: issue comments plus submitted reviews. Read through
/// the REST API rather than `gh pr view --json comments,reviews` because only
/// the REST payload carries the numeric ids that editing and deleting need.
pub fn discussion(cwd: &str, pr: u64) -> Result<Value, String> {
    let comments = gh_json(cwd, &["api", "--paginate", &format!("repos/{{owner}}/{{repo}}/issues/{pr}/comments")])
        .unwrap_or_else(|_| json!([]));
    let reviews = gh_json(cwd, &["api", "--paginate", &format!("repos/{{owner}}/{{repo}}/pulls/{pr}/reviews")])
        .unwrap_or_else(|_| json!([]));
    Ok(json!({ "comments": comments, "reviews": reviews }))
}

/// The status of the PR's CI checks: name, result and where to go look
/// when it fails.
pub fn checks(cwd: &str, pr: u64) -> Result<Value, String> {
    gh_json(cwd, &["pr", "view", &pr.to_string(), "--json", "statusCheckRollup"])
        .map(|v| v.get("statusCheckRollup").cloned().unwrap_or_else(|| json!([])))
}

/// Submits a review. Returns its URL.
pub fn submit_review(cwd: &str, pr: u64, event: &str, body: &str) -> Result<String, String> {
    check_body(body)?;
    // What GitHub is going to reject, said before going: requesting changes
    // without saying which comes back as a bare 422 with no explanation at all.
    if review_event(event) == "REQUEST_CHANGES" && body.trim().is_empty() {
        return Err("pedir cambios necesita un texto que diga cuáles".into());
    }
    let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{pr}/reviews");
    gh_cmd(cwd, &[
        "api", "--method", "POST", &endpoint,
        "-f", &format!("event={}", review_event(event)),
        "-f", &format!("body={body}"),
        "--jq", ".html_url",
    ])
    .map(|url| url.trim().to_string())
    // In plain words: why approving fails comes in English inside a 422, and
    // without translating it the key seemed to do nothing.
    .map_err(|error| explain_review_error(&error, cwd))
}

// ── Issue comments (the PR conversation) ──────────────────────────────────────

/// Why GitHub rejects a review. A 422 here can only mean one thing
/// —judging your own work—, because the other cause, requesting changes
/// without text, was already ruled out before calling. And `gh` doesn't say
/// why: it passes on the code and drops the response body.
fn explain_review_error(error: &str, cwd: &str) -> String {
    let account = active_account(cwd);
    if !error.contains("HTTP 422") {
        return explain_gh_error(error, account.as_deref());
    }
    match account {
        Some(user) => format!("GitHub no deja aprobar ni pedir cambios en un PR tuyo, y estás como {user}"),
        None => "GitHub no deja aprobar ni pedir cambios en un PR tuyo".to_string(),
    }
}

/// Posts a comment on the PR conversation. Returns its URL.
pub fn add_comment(cwd: &str, pr: u64, body: &str) -> Result<String, String> {
    check_body(body)?;
    let endpoint = format!("repos/{{owner}}/{{repo}}/issues/{pr}/comments");
    gh_cmd(cwd, &[
        "api", "--method", "POST", &endpoint,
        "-f", &format!("body={body}"),
        "--jq", ".html_url",
    ])
    .map(|url| url.trim().to_string())
}

pub fn update_comment(cwd: &str, pr: u64, id: u64, body: &str) -> Result<(), String> {
    check_body(body)?;
    let endpoint = issue_comment_endpoint(id);
    ensure_belongs_to_pr(cwd, &endpoint, "issue_url", pr, issue_url_matches_pr)?;
    gh_cmd(cwd, &["api", "--method", "PATCH", &endpoint, "-f", &format!("body={body}")]).map(|_| ())
}

pub fn delete_comment(cwd: &str, pr: u64, id: u64) -> Result<(), String> {
    let endpoint = issue_comment_endpoint(id);
    ensure_belongs_to_pr(cwd, &endpoint, "issue_url", pr, issue_url_matches_pr)?;
    gh_cmd(cwd, &["api", "--method", "DELETE", &endpoint]).map(|_| ())
}

// ── Review comments (inline, anchored to a file and line) ─────────────────────

/// Each comment carries `anchor`, the line every client draws it under.
pub fn list_review_comments(cwd: &str, pr: u64) -> Result<Value, String> {
    gh_json(cwd, &["api", "--paginate", &format!("repos/{{owner}}/{{repo}}/pulls/{pr}/comments")]).map(anchored)
}

/// The line of the new code a comment sits under: `line`, or for one on code
/// that changed since, the `original_line` it was written on.
pub fn comment_line(comment: &Value) -> Option<u64> {
    comment.get("line").filter(|line| !line.is_null()).or_else(|| comment.get("original_line")).and_then(Value::as_u64)
}

/// The comments with their `anchor` (`comment_line`) written in.
pub fn anchored(mut comments: Value) -> Value {
    for comment in comments.as_array_mut().into_iter().flatten() {
        comment["anchor"] = comment_line(comment).map_or(Value::Null, Value::from);
    }
    comments
}

/// Who wrote something on GitHub: `user.login` in the REST answers,
/// `author.login` in `gh pr view`'s.
pub fn author_login(entry: &Value) -> Option<&str> {
    ["user", "author"].iter().find_map(|key| entry.get(*key)?.get("login")?.as_str())
}

/// Posts an inline comment on `file`:`line` (optionally a range starting at
/// `start_line`). Returns its URL.
pub fn add_review_comment(
    cwd: &str,
    pr: u64,
    commit_id: &str,
    file: &str,
    line: u64,
    start_line: Option<u64>,
    body: &str,
) -> Result<String, String> {
    if line == 0 {
        return Err("line must be >= 1".into());
    }
    if !crate::branches::is_git_repo(cwd) {
        return Err("not a git repository".into());
    }
    check_body(body)?;
    check_commit_sha(commit_id)?;
    if !crate::vcs::is_safe_relative_path(file) {
        return Err(format!("unsafe path: {file}"));
    }
    let mut args = vec![
        "api".to_string(),
        format!("repos/{{owner}}/{{repo}}/pulls/{pr}/comments"),
        "-f".to_string(), format!("body={body}"),
        "-f".to_string(), format!("commit_id={commit_id}"),
        "-f".to_string(), format!("path={file}"),
        "-F".to_string(), format!("line={line}"),
        "-f".to_string(), "side=RIGHT".to_string(),
    ];
    if let Some(start) = start_line.filter(|s| *s < line) {
        args.extend(["-F".to_string(), format!("start_line={start}"), "-f".to_string(), "start_side=RIGHT".to_string()]);
    }
    args.extend(["--jq".to_string(), ".html_url".to_string()]);
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    gh_cmd(cwd, &borrowed).map(|url| url.trim().to_string())
}

pub fn update_review_comment(cwd: &str, pr: u64, id: u64, body: &str) -> Result<(), String> {
    check_body(body)?;
    let endpoint = review_comment_endpoint(id);
    ensure_belongs_to_pr(cwd, &endpoint, "pull_request_url", pr, pull_url_matches_pr)?;
    gh_cmd(cwd, &["api", "--method", "PATCH", &endpoint, "-f", &format!("body={body}")]).map(|_| ())
}

pub fn delete_review_comment(cwd: &str, pr: u64, id: u64) -> Result<(), String> {
    let endpoint = review_comment_endpoint(id);
    ensure_belongs_to_pr(cwd, &endpoint, "pull_request_url", pr, pull_url_matches_pr)?;
    gh_cmd(cwd, &["api", "--method", "DELETE", &endpoint]).map(|_| ())
}

/// Replies to an inline comment thread. Returns the reply's URL.
/// Where GitHub hangs a line comment's replies: under the PR and the
/// comment, not under the bare comment. Without the PR number in between the
/// route doesn't exist, so replying returned a 404 —and the desktop, which
/// calls here, couldn't either.
fn reply_endpoint(pr: u64, id: u64) -> String {
    format!("repos/{{owner}}/{{repo}}/pulls/{pr}/comments/{id}/replies")
}

pub fn reply_review_comment(cwd: &str, pr: u64, id: u64, body: &str) -> Result<String, String> {
    check_body(body)?;
    ensure_belongs_to_pr(cwd, &review_comment_endpoint(id), "pull_request_url", pr, pull_url_matches_pr)?;
    let endpoint = reply_endpoint(pr, id);
    gh_cmd(cwd, &["api", "--method", "POST", &endpoint, "-f", &format!("body={body}"), "--jq", ".html_url"])
        .map(|url| url.trim().to_string())
}

/// The comment left on a whole file. GitHub has no place for that in the
/// PR conversation, so it goes as a normal comment headed by the path —
/// that's what the desktop button does, and without this the CLI would
/// have invented another format for the same thing.
pub fn file_comment_body(path: &str, body: &str) -> String {
    format!("**{path}**\n\n{}", body.trim())
}

#[cfg(test)]
mod comment_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_comment_sits_on_its_line_or_where_it_was_written() {
        assert_eq!(comment_line(&json!({ "line": 7, "original_line": 3 })), Some(7));
        assert_eq!(comment_line(&json!({ "line": null, "original_line": 3 })), Some(3), "its code changed since");
        assert_eq!(comment_line(&json!({})), None);
        let anchored = anchored(json!([{ "line": null, "original_line": 3 }]));
        assert_eq!(anchored[0]["anchor"], 3);
    }

    #[test]
    fn the_author_is_read_from_either_answer() {
        assert_eq!(author_login(&json!({ "user": { "login": "ana" } })), Some("ana"));
        assert_eq!(author_login(&json!({ "author": { "login": "luis" } })), Some("luis"));
        assert_eq!(author_login(&json!({})), None);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_comment_says_which_file_it_is_about() {
        let body = super::file_comment_body("src/a.rs", "  esto sobra  ");
        assert_eq!(body, "**src/a.rs**\n\nesto sobra");
    }




    #[test]
    fn a_rejected_review_says_what_github_will_not_let_you_do() {
        // Approving and requesting changes failed and commenting didn't, which is
        // exactly what GitHub allows on your own PR. `gh` only passes on the code
        // and drops the body, where the reason is, so there's no phrase to look for.
        let said = super::explain_review_error("gh: Unprocessable Entity (HTTP 422)", "/repo");

        assert!(said.contains("un PR tuyo"), "{said}");
    }

    #[test]
    fn asking_for_changes_without_saying_which_is_stopped_before_going() {
        // That also comes back as a bare 422, and it can be fixed right here.
        let said = super::submit_review("/repo", 1, "request-changes", "  ").unwrap_err();

        assert!(said.contains("necesita un texto"), "{said}");
    }

    #[test]
    fn other_failures_keep_their_own_explanation() {
        let raw = "GraphQL: Could not resolve to a Repository with the name 'x/y'.";

        let said = super::explain_review_error(raw, "/repo");

        assert!(said.contains("GitHub no encuentra x/y"), "{said}");
    }

    #[test]
    fn a_reply_hangs_off_the_pr_and_the_comment() {
        // The route without the PR number in between doesn't exist on GitHub: it
        // returned 404 and replying went nowhere.
        assert_eq!(
            super::reply_endpoint(10, 3696467449),
            "repos/{owner}/{repo}/pulls/10/comments/3696467449/replies",
        );
    }

    #[test]
    fn a_repo_that_is_not_on_github_says_so_instead_of_quoting_graphql() {
        // gh's stderr says "GraphQL: Could not resolve to a Repository",
        // which on a twenty-four-column rail gets cut before reaching the only
        // thing that matters: that repo isn't on GitHub.
        let raw = "GraphQL: Could not resolve to a Repository with the name 'irontec-comms/deitu'. (repository)";

        let said = super::explain_gh_error(raw, None);

        assert!(said.contains("irontec-comms/deitu"), "el nombre del repo se conserva");
        assert!(said.contains("GitHub"));
        assert!(!said.contains("GraphQL"), "no se le enseña la jerga de la API");
    }

    #[test]
    fn the_active_account_is_read_from_what_gh_prints() {
        let status = "github.com\n  ✓ Logged in to github.com account R0MADEV (keyring)\n  - Active account: true\n";

        assert_eq!(super::account_in(status).as_deref(), Some("R0MADEV"));
        assert_eq!(super::account_in("not logged in"), None);
    }

    #[test]
    fn with_two_accounts_it_names_the_one_that_was_used() {
        // `gh` has one global active account while git changes with the folder:
        // in a repo from another organisation the listing fails without saying
        // why, and the account is precisely the why.
        let raw = "GraphQL: Could not resolve to a Repository with the name 'irontec-comms/deitu'. (repository)";

        let said = super::explain_gh_error(raw, Some("R0MADEV"));

        assert!(said.contains("R0MADEV"), "dice con cuál lo ha intentado");
        assert!(said.contains("gh auth switch"), "y cómo cambiarla");
    }

    #[test]
    fn an_error_we_do_not_know_is_passed_through_untouched() {
        // Over-translating hides the real problem.
        assert_eq!(super::explain_gh_error("gh: not logged in", None), "gh: not logged in");
    }
    use super::*;

    #[test]
    fn issue_url_matches_pr_accepts_matching_pr() {
        assert!(issue_url_matches_pr("https://api.github.com/repos/acme/widget/issues/42", 42));
    }

    #[test]
    fn issue_url_matches_pr_rejects_other_pr() {
        assert!(!issue_url_matches_pr("https://api.github.com/repos/acme/widget/issues/42", 41));
        assert!(!issue_url_matches_pr("https://api.github.com/repos/acme/widget/issues/423", 42));
    }

    #[test]
    fn pull_url_matches_pr_accepts_matching_pr() {
        assert!(pull_url_matches_pr("https://api.github.com/repos/acme/widget/pulls/42", 42));
    }

    #[test]
    fn pull_url_matches_pr_rejects_other_pr() {
        assert!(!pull_url_matches_pr("https://api.github.com/repos/acme/widget/pulls/423", 42));
        assert!(!pull_url_matches_pr("https://api.github.com/repos/acme/widget/issues/42", 42));
    }

    #[test]
    fn review_event_maps_the_three_github_events() {
        assert_eq!(review_event("approve"), "APPROVE");
        assert_eq!(review_event("REQUEST_CHANGES"), "REQUEST_CHANGES");
        // As the CLI's help spells it: it ended up as a comment.
        assert_eq!(review_event("request-changes"), "REQUEST_CHANGES");
        assert_eq!(review_event("COMMENT"), "COMMENT");
    }

    #[test]
    fn review_event_falls_back_to_comment_for_anything_else() {
        // Never forwards client input verbatim: an unknown event becomes the
        // harmless one instead of reaching the API as-is.
        assert_eq!(review_event("MERGE"), "COMMENT");
        assert_eq!(review_event(""), "COMMENT");
    }

    #[test]
    fn check_body_rejects_an_oversized_comment() {
        assert!(check_body(&"x".repeat(MAX_BODY_BYTES)).is_ok());
        assert!(check_body(&"x".repeat(MAX_BODY_BYTES + 1)).is_err());
    }

    #[test]
    fn check_commit_sha_accepts_only_hex() {
        assert!(check_commit_sha("abc123def4567890").is_ok());
        assert!(check_commit_sha("").is_err());
        assert!(check_commit_sha("../../etc/passwd").is_err());
        assert!(check_commit_sha(&"a".repeat(41)).is_err());
    }

    fn check(conclusion: Option<&str>, state: Option<&str>, status: Option<&str>) -> PrCheck {
        PrCheck {
            name: Some("build".into()),
            context: None,
            conclusion: conclusion.map(str::to_string),
            state: state.map(str::to_string),
            status: status.map(str::to_string),
        }
    }

    #[test]
    fn a_finished_check_is_read_from_its_conclusion() {
        assert_eq!(check_verdict(&check(Some("SUCCESS"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("NEUTRAL"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("SKIPPED"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("FAILURE"), None, None)), CheckVerdict::Failed);
        assert_eq!(check_verdict(&check(Some("TIMED_OUT"), None, None)), CheckVerdict::Failed);
        assert_eq!(check_verdict(&check(Some("startup_failure"), None, None)), CheckVerdict::Failed);
    }

    #[test]
    fn one_that_needs_a_person_is_not_passing() {
        // GitHub won't let you merge with an action_required: counting it as a pass
        // is exactly what must not happen.
        assert_eq!(check_verdict(&check(Some("ACTION_REQUIRED"), None, None)), CheckVerdict::Failed);
    }

    #[test]
    fn one_still_running_is_read_from_the_state_or_the_status() {
        assert_eq!(check_verdict(&check(None, Some("PENDING"), None)), CheckVerdict::Pending);
        assert_eq!(check_verdict(&check(None, Some("EXPECTED"), None)), CheckVerdict::Pending);
        assert_eq!(check_verdict(&check(None, None, Some("IN_PROGRESS"))), CheckVerdict::Pending);
        // An empty conclusion doesn't hide a status that does say something.
        assert_eq!(check_verdict(&check(Some(""), None, Some("QUEUED"))), CheckVerdict::Pending);
    }

    #[test]
    fn nothing_recognisable_never_blocks_the_badge() {
        assert_eq!(check_verdict(&check(None, None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("WHATEVER"), None, None)), CheckVerdict::Passed);
    }

    #[test]
    fn the_report_counts_each_kind_and_keeps_the_order() {
        let report = checks_report(&[
            check(Some("SUCCESS"), None, None),
            check(Some("FAILURE"), None, None),
            check(None, None, Some("IN_PROGRESS")),
        ]);
        assert_eq!((report.failed, report.pending, report.total), (1, 1, 3));
        assert_eq!(
            report.verdicts,
            vec![CheckVerdict::Passed, CheckVerdict::Failed, CheckVerdict::Pending]
        );
        let empty = checks_report(&[]);
        assert_eq!((empty.failed, empty.pending, empty.total), (0, 0, 0));
    }

    #[test]
    fn a_branch_or_base_that_is_not_a_branch_name_is_refused() {
        assert!(view_branch(".", "--flag").is_err());
        assert!(create(".", "main; rm -rf /").is_err());
    }

    #[test]
    fn without_github_creating_a_pr_falls_back_to_the_compare_url() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("pr-create");
        commit_file(&repo.0, "root\n", "root");
        run(&repo.0, &["remote", "add", "origin", "https://github.com/acme/demo.git"]);
        run(&repo.0, &["checkout", "-qb", "feat/x"]);

        let url = create(repo.0.to_str().unwrap(), "main").unwrap();
        assert_eq!(url, "https://github.com/acme/demo/compare/main...feat/x?expand=1");
    }
}
