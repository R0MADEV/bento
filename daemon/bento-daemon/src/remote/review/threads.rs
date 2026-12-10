//! What the phone needs from a PR's conversations: the
//! line comments, whether their thread is resolved, and being able to resolve it.
//!
//! Separate from the rest because `mod.rs` no longer fits, and because this is one thing:
//! reading a conversation and settling it.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;

use super::super::{Auth, RemoteState, authorized};
use super::PrQuery;

/// What resolving needs: the comment being viewed and which way.
#[derive(Deserialize)]
pub struct ResolveBody {
    pub comment_id: u64,
    pub resolved: bool,
}

/// The PR's line comments, to read them under the line they
/// talk about instead of in a separate list.
pub async fn review_pr_line_comments_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    let Some((cwd, pr)) = checked(&state, q) else {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    };
    match bento_review::pr::list_review_comments(&cwd, pr) {
        Ok(value) => Json(value).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// The conversations with their resolved mark, GitHub's.
pub async fn review_pr_threads_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    let Some((cwd, pr)) = checked(&state, q) else {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    };
    match bento_review::threads::review_threads(&cwd, pr) {
        Ok(value) => Json(value).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// The ids of the PR's comments whose thread is resolved
/// (`bento_review::threads::resolved_comment_ids`), the rule every client
/// marks them by.
pub async fn review_pr_resolved_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    let Some((cwd, pr)) = checked(&state, q) else {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    };
    match bento_review::threads::review_threads(&cwd, pr) {
        Ok(threads) => Json(bento_review::threads::resolved_comment_ids(&threads)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// Resolves a comment's conversation, or reopens it. It goes by the
/// comment because that's what the phone has at hand: GitHub resolves
/// threads, not individual comments.
pub async fn review_pr_resolve_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
    Json(body): Json<ResolveBody>,
) -> impl IntoResponse {
    let Some((cwd, pr)) = checked(&state, q) else {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    };
    let threads = match bento_review::threads::review_threads(&cwd, pr) {
        Ok(threads) => threads,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let Some(thread) = bento_review::threads::thread_of(&threads, body.comment_id) else {
        return (StatusCode::NOT_FOUND, "ese comentario no está en ningún hilo").into_response();
    };
    match bento_review::threads::set_thread_resolved(&cwd, &thread, body.resolved) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// Replies to the marked comment, inside its thread.
pub async fn review_pr_reply_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
    Json(body): Json<ReplyBody>,
) -> impl IntoResponse {
    let Some((cwd, pr)) = checked(&state, q) else {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    };
    match bento_review::pr::reply_review_comment(&cwd, pr, body.comment_id, &body.body) {
        Ok(url) => Json(url).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

#[derive(Deserialize)]
pub struct ReplyBody {
    pub comment_id: u64,
    pub body: String,
}

/// The token and the data every request needs, in one place: without the
/// project and the PR there's nothing to look at.
fn checked(state: &Arc<RemoteState>, q: PrQuery) -> Option<(String, u64)> {
    if !authorized(state, &Auth { token: q.token }) {
        return None;
    }
    let cwd = q.cwd.filter(|s| !s.is_empty())?;
    Some((cwd, q.pr?))
}
