//! `/api/review/diff/lines` and `/api/review/diff/split`: a patch the page
//! already has, as the numbered lines (one column) or the paired rows (two)
//! every client draws from (`bento_review::diff_lines`). The line numbers are
//! what review comments anchor to, so the page never counts them itself.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use bento_review::diff_lines::{diff_lines, split_rows, DiffLine, DiffLineKind, SplitRow};
use bento_syntax::{tokens, Token};
use serde::Serialize;
use std::sync::Arc;

use super::super::{authorized, Auth, RemoteState};

/// A line with its code's tokens (`bento_syntax`), the words the CLI and the
/// phone colour code with; git's own lines carry none.
#[derive(Serialize)]
struct CodeLine {
    #[serde(flatten)]
    line: DiffLine,
    tokens: Vec<Token>,
}

#[derive(Serialize)]
struct CodeRow {
    left: Option<CodeLine>,
    right: Option<CodeLine>,
}

fn code_line(line: DiffLine) -> CodeLine {
    let is_code = matches!(line.kind, DiffLineKind::Context | DiffLineKind::Added | DiffLineKind::Removed);
    let tokens = if is_code { tokens(&line.text, &line.file) } else { Vec::new() };
    CodeLine { line, tokens }
}

fn code_lines(patch: &str) -> Vec<CodeLine> {
    let mut lines = Vec::new();
    for line in diff_lines(patch) {
        lines.push(code_line(line));
    }
    lines
}

fn code_rows(patch: &str) -> Vec<CodeRow> {
    let mut rows = Vec::new();
    for SplitRow { left, right } in split_rows(diff_lines(patch)) {
        rows.push(CodeRow { left: left.map(code_line), right: right.map(code_line) });
    }
    rows
}

/// A PR's numbered diff: one column, or two when `view` is "split".
#[derive(serde::Deserialize)]
pub struct PrDiffQuery {
    pub token: Option<String>,
    pub cwd: Option<String>,
    pub pr: Option<u64>,
    pub view: Option<String>,
}

/// The patch as the page draws it: numbered lines, or paired rows.
fn numbered(patch: &str, split: bool) -> serde_json::Value {
    if split {
        return serde_json::to_value(code_rows(patch)).unwrap_or_default();
    }
    serde_json::to_value(code_lines(patch)).unwrap_or_default()
}

/// `/api/review/pr/diff_lines`: a PR's diff, already numbered, so the page
/// doesn't send it back to be numbered.
pub async fn pr_diff_lines_handler(State(state): State<Arc<RemoteState>>, Query(q): Query<PrDiffQuery>) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let Some(cwd) = q.cwd.filter(|cwd| !cwd.is_empty()) else {
        return (StatusCode::BAD_REQUEST, "missing cwd").into_response();
    };
    let Some(pr) = q.pr else {
        return (StatusCode::BAD_REQUEST, "missing pr").into_response();
    };
    let split = q.view.as_deref() == Some("split");
    let answer = tokio::task::spawn_blocking(move || bento_review::pr::diff(&cwd, pr).map(|patch| numbered(&patch, split))).await;
    match answer {
        Ok(Ok(numbered)) => Json(numbered).into_response(),
        Ok(Err(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

pub async fn diff_lines_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    patch: String,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(code_lines(&patch)).into_response()
}

pub async fn diff_split_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    patch: String,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(code_rows(&patch)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::PtyManager;

    fn state() -> Arc<RemoteState> {
        Arc::new(RemoteState { manager: PtyManager::default(), token: "secret".into() })
    }

    async fn call(token: Option<&str>, patch: &str) -> (StatusCode, serde_json::Value) {
        let auth = Auth { token: token.map(String::from) };
        let response = diff_split_handler(State(state()), Query(auth), patch.to_string()).await.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn without_the_token_it_refuses() {
        let (status, _) = call(Some("wrong"), "@@ -1 +1 @@\n-a\n+b\n").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn it_answers_the_shared_numbered_lines() {
        let patch = "diff --git a/x.ts b/x.ts\n@@ -1 +1,2 @@\n-a\n\\ No newline at end of file\n+b\n+c\n";
        let auth = Auth { token: Some("secret".into()) };
        let response = diff_lines_handler(State(state()), Query(auth), patch.to_string()).await.into_response();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let lines: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        let expected = serde_json::to_value(code_lines(patch)).expect("json");
        assert_eq!(lines, expected);
        assert_eq!(lines[4]["newNo"], 2, "git's note is not a line");
        assert_eq!(lines[4]["file"], "x.ts", "the file a comment is anchored to");
    }

    /// The page colours code with the words the CLI and the phone use
    /// (`bento_syntax`), not with lists of its own.
    #[tokio::test]
    async fn each_line_comes_with_its_code_s_tokens() {
        let patch = "diff --git a/x.ts b/x.ts\n@@ -1 +1 @@\n-let a = 1\n+const a = 2\n";
        let auth = || Auth { token: Some("secret".into()) };
        let body = |response: axum::response::Response| async move {
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
            serde_json::from_slice::<serde_json::Value>(&bytes).expect("json")
        };

        let lines = body(diff_lines_handler(State(state()), Query(auth()), patch.to_string()).await.into_response()).await;
        let added = &lines[3];
        assert_eq!(added["tokens"][0]["kind"], "keyword");
        assert_eq!(added["tokens"][0]["text"], "const");
        assert_eq!(lines[1]["tokens"], serde_json::json!([]), "a hunk line is not code");

        let rows = body(diff_split_handler(State(state()), Query(auth()), patch.to_string()).await.into_response()).await;
        assert_eq!(rows[2]["right"]["tokens"][0]["text"], "const");
    }

    #[tokio::test]
    async fn the_numbered_lines_need_the_token_too() {
        let auth = Auth { token: Some("wrong".into()) };
        let response = diff_lines_handler(State(state()), Query(auth), "@@ -1 +1 @@\n-a\n+b\n".into()).await.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    /// The phone used to fetch a PR's diff and post it straight back to be
    /// numbered: the whole diff crossed the phone's network twice.
    #[test]
    fn a_pr_s_diff_comes_already_numbered_in_either_view() {
        let patch = "diff --git a/x.ts b/x.ts\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(numbered(patch, false), serde_json::to_value(code_lines(patch)).unwrap());
        assert_eq!(numbered(patch, true), serde_json::to_value(code_rows(patch)).unwrap());
    }

    #[tokio::test]
    async fn a_pr_s_numbered_diff_needs_the_token() {
        let query = PrDiffQuery { token: Some("wrong".into()), cwd: Some("/repo".into()), pr: Some(1), view: None };
        let response = pr_diff_lines_handler(State(state()), Query(query)).await.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_pr_s_numbered_diff_needs_the_project_and_the_pr() {
        let query = PrDiffQuery { token: Some("secret".into()), cwd: None, pr: Some(1), view: None };
        let response = pr_diff_lines_handler(State(state()), Query(query)).await.into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let query = PrDiffQuery { token: Some("secret".into()), cwd: Some("/repo".into()), pr: None, view: None };
        let response = pr_diff_lines_handler(State(state()), Query(query)).await.into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn it_answers_the_shared_split_rows() {
        let patch = "diff --git a/x.ts b/x.ts\n@@ -1 +1 @@\n-a\n+b\n";
        let (status, rows) = call(Some("secret"), patch).await;
        assert_eq!(status, StatusCode::OK);
        let expected = serde_json::to_value(code_rows(patch)).expect("json");
        assert_eq!(rows, expected);
        assert_eq!(rows[2]["right"]["newNo"], 1, "camelCase, as the pages read it");
    }
}
