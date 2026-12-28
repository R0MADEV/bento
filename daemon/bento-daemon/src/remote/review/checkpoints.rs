//! HTTP handlers for the review checkpoint store. The store itself lives in
//! `bento_review::checkpoints`, shared with the desktop app and the CLI.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
};
use std::sync::Arc;

use super::super::{Auth, RemoteState, authorized};

pub use bento_review::checkpoints::{
    delete_checkpoint, list_checkpoint_metas, now_iso8601,
    save_checkpoint, Checkpoint, CheckpointMeta,
};

// GET /api/review/checkpoints?cwd=…
pub async fn list_checkpoints_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<CheckpointMeta>>, StatusCode> {
    if !authorized(&state, &auth) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let cwd = params.get("cwd").ok_or(StatusCode::BAD_REQUEST)?;
    Ok(Json(list_checkpoint_metas(cwd)))
}

// GET /api/review/checkpoint?cwd=…[&base=…][&run_id=…]
pub async fn get_checkpoint_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Checkpoint>, StatusCode> {
    if !authorized(&state, &auth) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let cwd = params.get("cwd").ok_or(StatusCode::BAD_REQUEST)?;
    // With a run id, that review; without one, the newest of the branch
    // `base` names (none: the checked-out one, the working tree).
    let found = match (params.get("run_id"), params.get("base")) {
        (Some(run), Some(base)) => bento_review::checkpoints::get_run(cwd, base, run),
        (_, base) => bento_review::checkpoints::of_branch(cwd, base.map(String::as_str)),
    };
    found.map(Json).ok_or(StatusCode::NOT_FOUND)
}

// PUT /api/review/checkpoint  (body: Checkpoint JSON)
pub async fn put_checkpoint_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Json(cp): Json<Checkpoint>,
) -> StatusCode {
    if !authorized(&state, &auth) {
        return StatusCode::UNAUTHORIZED;
    }
    if cp.content.trim().is_empty() {
        return StatusCode::BAD_REQUEST;
    }
    match save_checkpoint(&cp) {
        Ok(()) => StatusCode::OK,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

// GET /api/review/viewed?cwd=…[&branch=…][&base=…]
//
// Kept by the branch reviewed (none: the checked-out one); `base` is what
// this page keyed them by before, read until the branch has its own.
//
// The already-reviewed files. The store (`bento_review::viewed`) has always been
// shared by the desktop and the CLI; over HTTP there was no way to reach it,
// so nothing could be marked from the phone.
pub async fn get_viewed_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<String>>, StatusCode> {
    if !authorized(&state, &auth) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let cwd = params.get("cwd").ok_or(StatusCode::BAD_REQUEST)?;
    let (branch, base) = (params.get("branch").map(String::as_str), params.get("base").map(String::as_str));
    Ok(Json(bento_review::viewed::of_review(cwd, branch, base)))
}

// GET /api/review/context?cwd=…[&branch=…]
//
// What was last said about the branch before reviewing it, in any client
// (`bento_review::author_context`). Running a review is what keeps it.
pub async fn get_context_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<String>, StatusCode> {
    if !authorized(&state, &auth) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let cwd = params.get("cwd").ok_or(StatusCode::BAD_REQUEST)?;
    Ok(Json(bento_review::author_context::of_review(cwd, params.get("branch").map(String::as_str))))
}

// PUT /api/review/viewed  (body: { cwd, branch?, base?, paths })
pub async fn set_viewed_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Json(body): Json<ViewedBody>,
) -> StatusCode {
    if !authorized(&state, &auth) {
        return StatusCode::UNAUTHORIZED;
    }
    match bento_review::viewed::set_of_review(&body.cwd, body.branch.as_deref(), body.base.as_deref(), &body.paths) {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[derive(serde::Deserialize)]
pub struct ViewedBody {
    pub cwd: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    pub paths: Vec<String>,
}

// DELETE /api/review/checkpoint?cwd=…&base=…[&run_id=…]
pub async fn delete_checkpoint_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> StatusCode {
    if !authorized(&state, &auth) {
        return StatusCode::UNAUTHORIZED;
    }
    let Some(cwd) = params.get("cwd") else { return StatusCode::BAD_REQUEST };
    let Some(base) = params.get("base") else { return StatusCode::BAD_REQUEST };
    // Naming the run is what makes this reach a review saved today; without
    // it only the runless entry was ever removed.
    let _ = delete_checkpoint(cwd, base, params.get("run_id").map(String::as_str));
    StatusCode::OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::PtyManager;

    fn state(token: &str) -> Arc<RemoteState> {
        Arc::new(RemoteState {
            manager: PtyManager::new(),
            token: token.to_string(),
        })
    }

    fn auth(token: Option<&str>) -> Auth {
        Auth { token: token.map(str::to_string) }
    }

    fn a_checkpoint(content: &str) -> Checkpoint {
        Checkpoint {
            cwd: "/repo-http".into(),
            base: "main".into(),
            content: content.into(),
            saved_at: now_iso8601(),
            run_id: Some("run-http".into()), project: None,
            branch: None,
            commit: None,
            session_id: None,
            session_agent: None,
        }
    }

    #[tokio::test]
    async fn saving_without_the_token_is_refused() {
        // The phone reaches this over the network. Everything here writes to
        // the same store the desktop reads.
        let status = put_checkpoint_handler(
            State(state("s3cr3t")),
            Query(auth(Some("otro"))),
            Json(a_checkpoint("informe")),
        )
        .await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn an_empty_review_is_not_worth_saving() {
        // A blank checkpoint would take the place of the branch's real one in
        // the history and answer the next reopen with nothing.
        let status = put_checkpoint_handler(
            State(state("s3cr3t")),
            Query(auth(Some("s3cr3t"))),
            Json(a_checkpoint("   \n  ")),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn listing_without_the_token_is_refused_too() {
        let params = std::collections::HashMap::from([("cwd".to_string(), "/repo-http".to_string())]);
        let answer = list_checkpoints_handler(
            State(state("s3cr3t")),
            Query(auth(None)),
            Query(params),
        )
        .await;

        assert!(matches!(answer, Err(StatusCode::UNAUTHORIZED)));
    }

    #[tokio::test]
    async fn asking_for_a_review_without_saying_which_repo_is_a_bad_request() {
        let answer = get_checkpoint_handler(
            State(state("s3cr3t")),
            Query(auth(Some("s3cr3t"))),
            Query(std::collections::HashMap::new()),
        )
        .await;

        assert!(matches!(answer, Err(StatusCode::BAD_REQUEST)));
    }

    #[tokio::test]
    async fn marking_a_file_as_read_without_the_token_is_refused() {
        let status = set_viewed_handler(
            State(state("s3cr3t")),
            Query(auth(None)),
            Json(ViewedBody { cwd: "/repo".into(), branch: None, base: Some("main".into()), paths: vec!["a.rs".into()] }),
        )
        .await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn asking_what_is_read_without_a_branch_asks_about_the_checked_out_one() {
        // Marks are per project and reviewed branch: without naming it, the one
        // checked out; outside a repo there are none, and nothing is read.
        let params = std::collections::HashMap::from([("cwd".to_string(), "/no/es/un/repo".to_string())]);
        let answer = get_viewed_handler(State(state("s3cr3t")), Query(auth(Some("s3cr3t"))), Query(params)).await;

        assert!(matches!(answer, Ok(Json(marks)) if marks.is_empty()));
    }

    #[tokio::test]
    async fn asking_what_is_read_without_the_project_is_a_bad_request() {
        let answer = get_viewed_handler(State(state("s3cr3t")), Query(auth(Some("s3cr3t"))), Query(std::collections::HashMap::new())).await;

        assert!(matches!(answer, Err(StatusCode::BAD_REQUEST)));
    }

    #[tokio::test]
    async fn the_author_s_context_needs_the_token_and_the_project() {
        let params = || Query(std::collections::HashMap::from([("cwd".to_string(), "/no/repo".to_string())]));
        let refused = get_context_handler(State(state("s3cr3t")), Query(auth(None)), params()).await;
        assert!(matches!(refused, Err(StatusCode::UNAUTHORIZED)));
        let nowhere = get_context_handler(State(state("s3cr3t")), Query(auth(Some("s3cr3t"))), Query(std::collections::HashMap::new())).await;
        assert!(matches!(nowhere, Err(StatusCode::BAD_REQUEST)));
        let nothing_said = get_context_handler(State(state("s3cr3t")), Query(auth(Some("s3cr3t"))), params()).await;
        assert!(matches!(nothing_said, Ok(Json(text)) if text.is_empty()));
    }
}
