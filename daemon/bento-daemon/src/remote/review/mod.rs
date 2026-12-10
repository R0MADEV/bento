mod ask;
mod checkpoints;
mod diff;
mod file_filter;
mod file_tree;
mod sse;
mod threads;

pub use ask::ask_handler;
pub use diff::{diff_lines_handler, diff_split_handler};
pub use file_filter::file_filter_handler;
pub use file_tree::file_tree_handler;
pub use threads::{
    review_pr_line_comments_handler, review_pr_reply_handler, review_pr_resolve_handler,
    review_pr_resolved_handler, review_pr_threads_handler,
};
pub(crate) use ask::ask;
pub use checkpoints::{
    delete_checkpoint_handler, get_checkpoint_handler, get_viewed_handler,
    list_checkpoints_handler, put_checkpoint_handler, set_viewed_handler,
};
pub(crate) use checkpoints::{
    delete_checkpoint, list_checkpoint_metas, now_iso8601, save_checkpoint,
    Checkpoint,
};


use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json, Response},
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::sync::Arc;

use super::{Auth, RemoteState, authorized};
use bento_review::vcs::is_safe_branch;
pub(crate) use bento_review::pr::{
    add_comment, add_review_comment, delete_comment, delete_review_comment, diff as pr_diff,
    list_open as list_prs, reply_review_comment, submit_review,
    update_comment, update_review_comment,
};
// The PR's thread as every client shows it (`bento_review::pr_discussion`).
pub(crate) use bento_review::pr_discussion::conversation as pr_comments;
pub(crate) use bento_review::threads::{review_threads, set_thread_resolved, thread_of};
// Las mismas que enseña el escritorio: locales y remotas, sin cortar a 20. La
// otra (`vcs::list_branches`) es "las 20 más recientes", que para elegir base
// se queda corta — `origin/main` ni aparecía.
pub(crate) use bento_review::branches::review_branches as list_branches;

// ── Query param structs ───────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ReviewQuery {
    pub token: Option<String>,
    pub cwd: Option<String>,
    pub base: Option<String>,
    pub branch: Option<String>,
    pub context: Option<String>,
    pub agents: Option<String>,
}

#[derive(Deserialize)]
pub struct ReviewFileQuery {
    pub token: Option<String>,
    pub cwd: Option<String>,
    pub base: Option<String>,
    pub path: Option<String>,
    /// La rama que se revisa, si se revisa una. Sin ella, el árbol de trabajo.
    pub branch: Option<String>,
}

#[derive(Deserialize)]
pub struct PrQuery {
    pub token: Option<String>,
    pub cwd: Option<String>,
    pub pr: Option<u64>,
}

#[derive(Deserialize)]
pub struct PrCommentBody {
    pub body: String,
    /// Con fichero y línea el comentario se ancla ahí, como en el escritorio y
    /// la TUI; sin ellos va al PR entero. Los dos campos llevaban aquí desde
    /// el principio sin que nadie los leyera.
    pub file: Option<String>,
    pub line: Option<u64>,
}

#[derive(Deserialize)]
pub struct PrSubmitBody {
    pub event: String,
    pub body: Option<String>,
}

// ── Shell helpers ─────────────────────────────────────────────────────────────

// ── /api/review (SSE) ─────────────────────────────────────────────────────────

pub async fn review_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<ReviewQuery>,
) -> Response {
    let auth = Auth { token: q.token };
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd {
        Some(c) if !c.is_empty() => c,
        _ => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let base = bento_review::branches::base_or_review_base(q.base.as_deref(), &cwd);
    if !is_safe_branch(&base) {
        return (StatusCode::BAD_REQUEST, "unsafe base").into_response();
    }
    let branch = q.branch.filter(|s| !s.is_empty());
    if let Some(ref br) = branch {
        if !is_safe_branch(br) {
            return (StatusCode::BAD_REQUEST, "unsafe branch").into_response();
        }
    }
    let context = q.context.unwrap_or_default();
    let agents = q.agents.unwrap_or_default();

    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    tokio::spawn(async move {
        run_review(cwd, base, branch, context, agents, tx).await;
    });

    let stream = tokio_stream::wrappers::ReceiverStream::new(rx)
        .map(|line| -> Result<axum::body::Bytes, std::convert::Infallible> {
            Ok(axum::body::Bytes::from(sse::review_frame(&line)))
        });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header("X-Accel-Buffering", "no")
        .body(Body::from_stream(stream))
        .unwrap()
}


/// Runs a full review and forwards it to the client as the flat text stream
/// this protocol has always spoken: control markers in `[BRACKETS]`, agent
/// text as-is. The review itself (validation, parallel analyses, verification)
/// lives in `bento_review::engine`, shared with the CLI, the phone client and
/// the desktop app (`review_run`).
///
/// A client that goes away cancels the review. The agents are minutes long and
/// billable: leaving them running for a stream nobody reads is what made "c"
/// in the CLI say "cancelado" while the work carried on.
pub(crate) async fn run_review(cwd: String, base: String, branch: Option<String>, context: String, agents_raw: String, tx: tokio::sync::mpsc::Sender<String>) {
    use bento_review::engine::{run_review_cancellable as engine_run, Agents, ReviewEvent, ReviewRequest};

    // The run is named and filed here, for every client: they used to make
    // up its id and save the document themselves, each its own way.
    let run_id = bento_review::checkpoints::new_run_id();
    let filing = Filing { cwd: cwd.clone(), base: base.clone(), branch: branch.clone(), run_id: run_id.clone() };
    let request = ReviewRequest {
        cwd,
        base,
        context,
        agents: bento_review::engine::parse_agents(&agents_raw),
    };
    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel::<ReviewEvent>(64);
    let cancel = bento_review::engine::CancelToken::default();
    let on_disconnect = cancel.clone();
    let _ = tx.send(bento_review::stream::run_line(&run_id)).await;
    let forwarding = tokio::spawn(async move {
        let mut session: Option<(String, String)> = None;
        while let Some(event) = event_rx.recv().await {
            match &event {
                ReviewEvent::Session { agent, id } => session = Some((agent.clone(), id.clone())),
                ReviewEvent::Document(document) => filing.file(document, session.clone()),
                _ => {}
            }
            let line = bento_review::stream::line_of(&event);
            if tx.send(line).await.is_err() {
                // The client is gone: stop the agents rather than finish a
                // report nobody will read.
                on_disconnect.cancel();
                break;
            }
        }
    });
    engine_run(&request, branch.as_deref(), &Agents, &event_tx, &cancel).await;
    drop(event_tx);
    let _ = forwarding.await;
}

/// Where a run's document is filed: its repo, what it compared, its id.
struct Filing {
    cwd: String,
    base: String,
    branch: Option<String>,
    run_id: String,
}

impl Filing {
    /// Saves the finished document, with the session that can answer
    /// questions about it. A blank one would hide the branch's last review.
    fn file(&self, document: &str, session: Option<(String, String)>) {
        if document.trim().is_empty() {
            return;
        }
        let (session_agent, session_id) = session.unzip();
        let cp = Checkpoint {
            cwd: self.cwd.clone(),
            base: self.base.clone(),
            content: document.to_string(),
            saved_at: now_iso8601(),
            session_id,
            session_agent,
            branch: self.branch.clone(),
            commit: None,
            run_id: Some(self.run_id.clone()),
        };
        let _ = save_checkpoint(&cp);
    }
}

// ── /api/review/files ─────────────────────────────────────────────────────────

pub async fn review_files_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<ReviewFileQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let base = bento_review::branches::base_or_review_base(q.base.as_deref(), &cwd);
    if !is_safe_branch(&base) {
        return (StatusCode::BAD_REQUEST, "unsafe base").into_response();
    }
    match bento_review::vcs::list_files_of(&cwd, &base, q.branch.as_deref()) {
        Ok(list) => Json(list).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/file ──────────────────────────────────────────────────────────

pub async fn review_file_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<ReviewFileQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let path = match q.path.filter(|s| !s.is_empty()) {
        Some(p) => p,
        None => return (StatusCode::BAD_REQUEST, "missing path").into_response(),
    };
    let base = bento_review::branches::base_or_review_base(q.base.as_deref(), &cwd);
    match bento_review::vcs::file_diff_of(&cwd, &path, &base, q.branch.as_deref()) {
        Ok(diff) => (StatusCode::OK, [("content-type", "text/plain")], diff).into_response(),
        Err(_) => (StatusCode::BAD_REQUEST, "unsafe path or base").into_response(),
    }
}

// ── /api/review/prs ───────────────────────────────────────────────────────────

pub async fn review_prs_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    match list_prs(&cwd) {
        Ok(json_str) => (StatusCode::OK, [("content-type", "application/json")], json_str).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/diff ───────────────────────────────────────────────────────

pub async fn review_pr_diff_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    match pr_diff(&cwd, pr) {
        Ok(diff) => (StatusCode::OK, [("content-type", "text/plain")], diff).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/comments ───────────────────────────────────────────────────

pub async fn review_pr_comments_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    match pr_comments(&cwd, pr) {
        Ok(value) => Json(value).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/comment (POST) ────────────────────────────────────────────

pub async fn review_pr_add_comment_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
    axum::Json(body): axum::Json<PrCommentBody>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    let anchored = body.file.as_deref().zip(body.line);
    let Some((file, line)) = anchored else {
        return match add_comment(&cwd, pr, &body.body) {
            Ok(_) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        };
    };
    // El commit al que se ancla sale de la rama del PR, que el daemon busca en
    // el listado: el móvil no tiene por qué acordarse de ella.
    let head = list_prs(&cwd)
        .ok()
        .and_then(|listing| bento_review::pr::head_ref_of(&listing, pr))
        .and_then(|branch| bento_review::vcs::git_cmd(&cwd, &["rev-parse", &branch]).ok());
    let Some(sha) = head else {
        return (StatusCode::BAD_REQUEST, "no se pudo resolver el commit del PR").into_response();
    };
    match add_review_comment(&cwd, pr, sha.trim(), file, line, None, &body.body) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/comment/:id (PUT) ─────────────────────────────────────────

pub async fn review_pr_update_comment_handler(
    State(state): State<Arc<RemoteState>>,
    Path(id): Path<u64>,
    Query(q): Query<PrQuery>,
    axum::Json(body): axum::Json<PrCommentBody>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    match update_comment(&cwd, pr, id, &body.body) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) if e == "comment does not belong to pr" => (StatusCode::FORBIDDEN, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/comment/:id (DELETE) ──────────────────────────────────────

pub async fn review_pr_delete_comment_handler(
    State(state): State<Arc<RemoteState>>,
    Path(id): Path<u64>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    match delete_comment(&cwd, pr, id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) if e == "comment does not belong to pr" => (StatusCode::FORBIDDEN, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/pr/submit (POST) ─────────────────────────────────────────────

pub async fn review_pr_submit_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
    axum::Json(body): axum::Json<PrSubmitBody>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    let pr = match q.pr {
        Some(n) => n,
        None => return (StatusCode::BAD_REQUEST, "missing pr").into_response(),
    };
    match submit_review(&cwd, pr, &body.event, body.body.as_deref().unwrap_or_default()) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

// ── /api/review/branches ──────────────────────────────────────────────────────

// GET /api/review/base?cwd=… — what a review compares against unless told
// otherwise (`bento_review::branches::review_base`), as every client starts.
pub async fn review_base_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let Some(cwd) = q.cwd.filter(|s| !s.is_empty()) else {
        return (StatusCode::BAD_REQUEST, "missing cwd").into_response();
    };
    Json(bento_review::branches::review_base(&cwd)).into_response()
}

pub async fn review_branches_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<PrQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, "missing cwd").into_response(),
    };
    Json(list_branches(&cwd).unwrap_or_default()).into_response()
}
