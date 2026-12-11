//! Jira for the phone, through the accounts saved on the Mac: its boards and
//! "my open issues" as lanes, an issue with its comments in markdown and the
//! states it can move to, and moving it or commenting on it. Everything is
//! `bento_jira`, the core the desktop and the CLI use; the credentials never
//! leave the Mac (see docs/remote-exposure.md).

use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json, Response},
};
use bento_jira::account::Account;
use bento_jira::board::{assignees, board_view, me_first, AgileBoard, Assignee, BoardLane};
use bento_jira::client::{client_for, is_issue_key, Client, TaskIssue, MY_OPEN_ISSUES};
use bento_jira::detail::{Comment, IssueDetail};
use bento_jira::transition::Transition;
use bento_jira::wiki::to_markdown;
use serde::Serialize;

use super::{authorized, Auth, RemoteState};

/// A saved account as the phone lists it (`mobile/contract/jira-accounts.json`):
/// never its email nor its token, but the board it was showing in any client
/// and whether it is the one every client opens on (`bento_jira::choice::opening`).
#[derive(Serialize)]
pub(super) struct AccountView {
    id: String,
    site: String,
    board: Option<AgileBoard>,
    opening: bool,
}

fn account_views(accounts: &[Account], opening: Option<&str>, board_of: impl Fn(&str) -> Option<AgileBoard>) -> Vec<AccountView> {
    let mut views = Vec::new();
    for account in accounts {
        let opens_on_it = opening == Some(account.id.as_str());
        views.push(AccountView { id: account.id.clone(), site: account.site.clone(), board: board_of(&account.id), opening: opens_on_it });
    }
    views
}


/// A board as the phone draws it (`mobile/contract/jira-board.json`): its
/// lanes, the people with issues on it, to filter by, and who the account's
/// user is among them.
#[derive(Serialize)]
pub(super) struct BoardView {
    lanes: Vec<BoardLane>,
    people: Vec<Assignee>,
    me: Option<String>,
}

/// An issue opened on the phone (`mobile/contract/jira-issue.json`): its text
/// in markdown, which a phone can draw, where the desktop draws Jira's HTML.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct IssueView {
    key: String,
    summary: String,
    status: String,
    status_category: String,
    url: String,
    assignee: String,
    reporter: String,
    priority: String,
    sprint: String,
    estimate: String,
    description: String,
    comments: Vec<Comment>,
    /// The states it can move to.
    transitions: Vec<Transition>,
}

impl IssueView {
    fn of(header: TaskIssue, detail: IssueDetail, comments: Vec<Comment>, transitions: Vec<Transition>) -> IssueView {
        let mut worded = Vec::new();
        for comment in comments {
            worded.push(Comment { body: to_markdown(&comment.body), ..comment });
        }
        let comments = worded;
        IssueView {
            key: header.key,
            summary: header.summary,
            status: header.status_name,
            status_category: header.status_category,
            url: header.url,
            assignee: detail.assignee,
            reporter: detail.reporter,
            priority: detail.priority,
            sprint: detail.sprint,
            estimate: detail.estimate,
            description: to_markdown(&detail.raw_description),
            comments,
            transitions,
        }
    }
}

/// What is commented: the text without its surrounding blanks; None when
/// nothing is left, which Jira would refuse anyway.
fn comment_text(body: &str) -> Option<String> {
    let text = body.trim();
    (!text.is_empty()).then(|| text.to_string())
}

type Params = Query<HashMap<String, String>>;

fn refused(status: StatusCode, why: impl Into<String>) -> Response {
    (status, why.into()).into_response()
}

/// Jira said no, or could not be reached: the phone is told, as a gateway would.
fn jira_failed(error: String) -> Response {
    refused(StatusCode::BAD_GATEWAY, error)
}

/// Why a request is turned down before it reaches Jira.
type Refusal = (StatusCode, String);

/// The client of the account the request names.
fn client_of(params: &HashMap<String, String>) -> Result<Client, Refusal> {
    let account = params.get("account").ok_or((StatusCode::BAD_REQUEST, "missing account".to_string()))?;
    client_for(account).map_err(|why| (StatusCode::NOT_FOUND, why))
}

/// The client and the issue key the request names, the key checked before
/// it reaches a Jira URL.
fn issue_of(params: &HashMap<String, String>) -> Result<(Client, String), Refusal> {
    let key = params.get("key").filter(|key| is_issue_key(key));
    let key = key.cloned().ok_or((StatusCode::BAD_REQUEST, "missing or invalid key".to_string()))?;
    Ok((client_of(params)?, key))
}

/// GET /api/jira/accounts
pub(super) async fn accounts_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match bento_jira::account::list() {
        Ok(accounts) => Json(account_views(&accounts, bento_jira::choice::opening_of(&accounts), bento_jira::choice::board)).into_response(),
        Err(why) => refused(StatusCode::INTERNAL_SERVER_ERROR, why),
    }
}

/// GET /api/jira/boards?account=[&filter=<text>]: Jira gives only the first
/// boards of all, so they are searched by name.
pub(super) async fn boards_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let client = match client_of(&params) {
        Ok(client) => client,
        Err(refusal) => return refusal.into_response(),
    };
    let filter = params.get("filter").map(String::as_str).unwrap_or_default();
    match client.boards(filter).await {
        Ok(boards) => Json(boards).into_response(),
        Err(why) => jira_failed(why),
    }
}

/// GET /api/jira/board?account=[&board=<id>][&assignee=<id>]: a board's lanes,
/// or without one the account's open issues in the three categories.
/// `assignee` keeps a board's issues of one person.
pub(super) async fn board_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let client = match client_of(&params) {
        Ok(client) => client,
        Err(refusal) => return refusal.into_response(),
    };
    let board = match params.get("board").map(|id| id.parse::<u64>()) {
        None => None,
        Some(Ok(id)) => Some(id),
        Some(Err(_)) => return refused(StatusCode::BAD_REQUEST, "invalid board"),
    };
    let assignee = params.get("assignee").map(String::as_str).unwrap_or_default();
    match board_view_of(&client, board, assignee).await {
        Ok(view) => Json(view).into_response(),
        Err(why) => jira_failed(why),
    }
}

async fn board_view_of(client: &Client, board: Option<u64>, assignee: &str) -> Result<BoardView, String> {
    let Some(board) = board else {
        let lanes = board_view(&client.search(MY_OPEN_ISSUES).await?, &[], "");
        return Ok(BoardView { lanes, people: Vec::new(), me: None });
    };
    let (issues, columns) = tokio::try_join!(client.board_issues(board), client.board_columns(board))?;
    // Who the user is only marks them among the people: not knowing is no failure.
    let me = client.me().await.ok().map(|me| me.account_id);
    Ok(BoardView { lanes: board_view(&issues, &columns, assignee), people: me_first(assignees(&issues), me.as_deref()), me })
}

/// The board a choice names: none (the open issues), or one by its digits and
/// the name it is shown with.
fn board_chosen(params: &HashMap<String, String>) -> Result<Option<AgileBoard>, Refusal> {
    let Some(id) = params.get("board") else { return Ok(None) };
    let id = id.parse::<u64>().map_err(|_| (StatusCode::BAD_REQUEST, "invalid board".to_string()))?;
    let name = params.get("name").filter(|name| {
        let is_usable_name = name.len() <= MAX_BOARD_NAME && !name.trim().is_empty();
        is_usable_name
    });
    let name = name.ok_or((StatusCode::BAD_REQUEST, "a board needs its name".to_string()))?;
    Ok(Some(AgileBoard { id, name: name.clone() }))
}

/// Longer than any board name Jira gives; what is kept stays small.
const MAX_BOARD_NAME: usize = 200;

/// POST /api/jira/choice?account=[&board=<id>&name=<name>]: the account is now
/// the one in use, showing that board, or its open issues; for every client.
pub(super) async fn choice_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let chosen = client_of(&params).and_then(|client| Ok((client.account().id.clone(), board_chosen(&params)?)));
    let (account, board) = match chosen {
        Ok(chosen) => chosen,
        Err(refusal) => return refusal.into_response(),
    };
    match bento_jira::choice::choose(&account, board.as_ref()) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(why) => refused(StatusCode::INTERNAL_SERVER_ERROR, why),
    }
}

/// GET /api/jira/issue?account=&key=
pub(super) async fn issue_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let (client, key) = match issue_of(&params) {
        Ok(issue) => issue,
        Err(refusal) => return refusal.into_response(),
    };
    let (header, read) = tokio::join!(client.task_issue(&key), async {
        tokio::try_join!(client.detail(&key), client.comments(&key), client.transitions(&key))
    });
    issue_answer(header, read)
}

/// What the issue's reads add up to. Jira failing fails them all, the header's
/// too (it says None on any error), so a failed read is Jira failing first.
fn issue_answer(header: Option<TaskIssue>, read: Result<(IssueDetail, Vec<Comment>, Vec<Transition>), String>) -> Response {
    let (detail, comments, transitions) = match read {
        Ok(read) => read,
        Err(why) => return jira_failed(why),
    };
    let Some(header) = header else {
        return refused(StatusCode::NOT_FOUND, "no such issue");
    };
    // Only those that lead somewhere else, as every client offers them.
    let transitions = bento_jira::transition::offered(&transitions, &header.status_name);
    Json(IssueView::of(header, detail, comments, transitions)).into_response()
}

/// POST /api/jira/transition?account=&key=&transition=<id>: moves the issue.
pub(super) async fn transition_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let (client, key) = match issue_of(&params) {
        Ok(issue) => issue,
        Err(refusal) => return refusal.into_response(),
    };
    let Some(transition) = params.get("transition").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())) else {
        return refused(StatusCode::BAD_REQUEST, "missing or invalid transition");
    };
    match client.apply_transition(&key, transition).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(why) => jira_failed(why),
    }
}

/// POST /api/jira/comment?account=&key= with the comment as the body.
pub(super) async fn comment_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params, body: String) -> Response {
    if !authorized(&state, &auth) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let (client, key) = match issue_of(&params) {
        Ok(issue) => issue,
        Err(refusal) => return refusal.into_response(),
    };
    let Some(text) = comment_text(&body) else {
        return refused(StatusCode::BAD_REQUEST, "empty comment");
    };
    match client.add_comment(&key, &text).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(why) => jira_failed(why),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Jira down or the token expired fails every read: that is Jira failing
    /// (502, which the phone words as such), not an issue that does not exist.
    #[test]
    fn jira_failing_is_not_a_missing_issue() {
        let answer = issue_answer(None, Err("503 Service Unavailable".into()));
        assert_eq!(answer.status(), StatusCode::BAD_GATEWAY);
    }
    use bento_jira::board::{Assignee, BoardCategory, BoardLane};
    use bento_jira::issue::Issue;
    use serde_json::Value;

    fn contract(name: &str) -> Value {
        let path = format!("{}/../../mobile/contract/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn account(id: &str) -> Account {
        Account { id: id.into(), site: format!("https://{id}"), email: "ana@acme.com".into(), token: "s3cret".into() }
    }

    #[test]
    fn an_account_comes_with_its_board_and_whether_every_client_opens_on_it_never_its_email_or_token() {
        let comms = AgileBoard { id: 12, name: "COMMS DEV open sprints".into() };
        let boards = |id: &str| (id == "acme.atlassian.net").then(|| comms.clone());

        let listed = account_views(&[account("acme.atlassian.net"), account("other.atlassian.net")], Some("acme.atlassian.net"), boards);

        assert_eq!(serde_json::to_value(listed).unwrap(), contract("jira-accounts.json"));
    }

    #[test]
    fn a_choice_names_a_board_by_its_digits_and_a_name_or_no_board_at_all() {
        let params = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();

        assert_eq!(board_chosen(&params(&[])), Ok(None), "the open issues");
        assert_eq!(board_chosen(&params(&[("board", "12"), ("name", "COMMS")])), Ok(Some(AgileBoard { id: 12, name: "COMMS".into() })));
        assert!(board_chosen(&params(&[("board", "12; rm")])).is_err());
        assert!(board_chosen(&params(&[("board", "12")])).is_err(), "a board needs its name to be shown");
    }

    #[test]
    fn the_board_has_the_contract_shape() {
        let issue = Issue {
            key: "DEITU-12".into(),
            summary: "Login con SSO".into(),
            status: "In Progress".into(),
            status_id: "3".into(),
            status_category: "indeterminate".into(),
            kind: "Story".into(),
            assignee: "Ana".into(),
            assignee_id: "a-1".into(),
            assignee_avatar: String::new(),
        };
        let lanes = vec![
            BoardLane { name: "En curso".into(), category: None, issues: vec![issue] },
            BoardLane { name: String::new(), category: Some(BoardCategory::Done), issues: vec![] },
        ];
        let people = vec![Assignee { id: "a-1".into(), name: "Ana".into(), avatar: String::new() }];

        let board = BoardView { lanes, people, me: Some("a-1".into()) };

        assert_eq!(serde_json::to_value(board).unwrap(), contract("jira-board.json"));
    }

    #[test]
    fn an_issue_comes_with_its_text_in_markdown_in_the_contract_shape() {
        let header = TaskIssue {
            key: "DEITU-12".into(),
            summary: "Login con SSO".into(),
            status_name: "In Progress".into(),
            status_category: "indeterminate".into(),
            account_id: "acme.atlassian.net".into(),
            url: "https://acme.atlassian.net/browse/DEITU-12".into(),
        };
        let detail = IssueDetail {
            raw_description: "*Retener:* re-INVITE en {{Sip.ts:488}}".into(),
            description: "<p>html the phone does not draw</p>".into(),
            assignee: "Ana".into(),
            reporter: "Luis".into(),
            priority: "High".into(),
            sprint: "Sprint 7".into(),
            estimate: "2h".into(),
            ..IssueDetail::default()
        };
        let comments = vec![Comment { author: "Luis".into(), created: "2026-12-01T10:00:00.000+0100".into(), body: "es _muy_ claro".into() }];
        let transitions = vec![Transition { id: "31".into(), name: "Done".into(), to_id: "10002".into(), to_name: "Done".into(), to_category: "done".into() }];

        let view = IssueView::of(header, detail, comments, transitions);

        assert_eq!(serde_json::to_value(view).unwrap(), contract("jira-issue.json"));
    }

    /// Only the transitions that lead somewhere else, as the desktop and the
    /// CLI offer them (`bento_jira::transition::offered`).
    #[tokio::test]
    async fn an_issue_offers_no_transition_to_the_status_it_is_in() {
        let header = TaskIssue { key: "K-1".into(), status_name: "In Progress".into(), ..TaskIssue::default() };
        let to = |name: &str| Transition { id: name.into(), name: name.into(), to_id: name.into(), to_name: name.into(), to_category: String::new() };
        let answer = issue_answer(Some(header), Ok((IssueDetail::default(), Vec::new(), vec![to("In Progress"), to("Done")])));

        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX).await.expect("body");
        let view: Value = serde_json::from_slice(&bytes).expect("json");
        let mut offered = Vec::new();
        for transition in view["transitions"].as_array().expect("transitions") {
            offered.push(transition["toName"].as_str().unwrap_or_default().to_string());
        }
        assert_eq!(offered, ["Done"]);
    }

    #[test]
    fn a_comment_is_its_text_trimmed_and_a_blank_one_is_none() {
        assert_eq!(comment_text("  listo  \n"), Some("listo".to_string()));
        assert_eq!(comment_text(" \n\t"), None);
    }
}
