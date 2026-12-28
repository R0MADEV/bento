//! The daemon's own reviews for the phone (`crate::review_runs`), the same
//! ones the socket gives the CLI and the desktop: launch, list, follow from
//! the first line, stop, launch again, take off the list. Closing the page
//! only stops the following.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bento_review::vcs::is_safe_branch;
use serde::Deserialize;

use super::super::{authorized, Auth, RemoteState};
use super::{sse, ReviewQuery};
use crate::review_runs::{self, Follow, Spec};

#[derive(Deserialize)]
pub struct RunQuery {
    pub token: Option<String>,
    pub run_id: Option<String>,
    pub cwd: Option<String>,
}

fn refused(status: StatusCode, why: &'static str) -> Response {
    (status, why).into_response()
}

/// The review asked for, checked as `/api/review` checks it.
fn spec_of(query: ReviewQuery) -> Result<Spec, &'static str> {
    let cwd = query.cwd.filter(|cwd| !cwd.is_empty()).ok_or("missing cwd")?;
    let base = bento_review::branches::base_or_review_base(query.base.as_deref(), &cwd);
    if !is_safe_branch(&base) {
        return Err("unsafe base");
    }
    let branch = query.branch.filter(|branch| !branch.is_empty());
    let is_unsafe = branch.as_deref().is_some_and(|branch| !is_safe_branch(branch));
    if is_unsafe {
        return Err("unsafe branch");
    }
    Ok(Spec { cwd, base, branch, context: query.context, agents: query.agents.unwrap_or_default(), in_terminal: query.terminal.unwrap_or(false) })
}

pub async fn start_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<ReviewQuery>) -> Response {
    if !authorized(&state, &Auth { token: query.token.clone() }) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let spec = match spec_of(query) {
        Ok(spec) => spec,
        Err(why) => return refused(StatusCode::BAD_REQUEST, why),
    };
    Json(crate::ipc::review_runs_answer(&review_runs::start(spec))).into_response()
}

pub async fn list_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    if !authorized(&state, &Auth { token: query.token }) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    Json(review_runs::list(query.cwd.as_deref())).into_response()
}

/// Every review by project, as the Tasks screen lists the tasks.
pub async fn groups_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    if !authorized(&state, &Auth { token: query.token }) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    // The shared projects are read from disk.
    match tokio::task::spawn_blocking(review_runs::groups).await {
        Ok(groups) => Json(groups).into_response(),
        Err(_) => refused(StatusCode::INTERNAL_SERVER_ERROR, "the reviews could not be listed"),
    }
}

/// The agents a review can be done with, as JSON: the same list the web
/// reads from `/agents.js`, for clients that are not a page.
pub async fn agents_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    if !authorized(&state, &Auth { token: query.token }) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    Json(&bento_review::agents::AGENTS).into_response()
}

/// The reviews by project with their sums: what every screen paints.
pub async fn overview_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    if !authorized(&state, &Auth { token: query.token }) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    // The shared projects are read from disk.
    match tokio::task::spawn_blocking(review_runs::overview).await {
        Ok(overview) => Json(overview).into_response(),
        Err(_) => refused(StatusCode::INTERNAL_SERVER_ERROR, "the reviews could not be listed"),
    }
}

/// Which review a request names, once it is allowed to name one.
fn run_of(state: &RemoteState, query: RunQuery) -> Result<String, (StatusCode, &'static str)> {
    if !authorized(state, &Auth { token: query.token }) {
        return Err((StatusCode::UNAUTHORIZED, "unauthorized"));
    }
    query.run_id.filter(|id| !id.is_empty()).ok_or((StatusCode::BAD_REQUEST, "missing run_id"))
}

fn done_or_missing(done: bool) -> Response {
    match done {
        true => StatusCode::NO_CONTENT.into_response(),
        false => refused(StatusCode::NOT_FOUND, "no such review, or not in that state"),
    }
}

pub async fn cancel_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    match run_of(&state, query) {
        Ok(id) => done_or_missing(review_runs::cancel(&id)),
        Err(refusal) => refusal.into_response(),
    }
}

pub async fn dismiss_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    match run_of(&state, query) {
        Ok(id) => done_or_missing(review_runs::dismiss(&id)),
        Err(refusal) => refusal.into_response(),
    }
}

pub async fn forget_report_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    match run_of(&state, query) {
        Ok(id) => done_or_missing(review_runs::forget_report(&id)),
        Err(refusal) => refusal.into_response(),
    }
}

pub async fn relaunch_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    let id = match run_of(&state, query) {
        Ok(id) => id,
        Err(refusal) => return refusal.into_response(),
    };
    let launched = tokio::task::spawn_blocking(move || review_runs::relaunch(&id).map(|started| crate::ipc::review_runs_answer(&started))).await;
    match launched {
        Ok(Some(answer)) => Json(answer).into_response(),
        _ => refused(StatusCode::NOT_FOUND, "no such review"),
    }
}

/// The end of a followed review, once: the page closes its stream on it
/// rather than let the browser reconnect and hear it all again.
const END_FRAME: &str = "data: {\"kind\":\"done\"}\n\n";

/// What the review said so far, then the rest as it comes, as SSE frames.
fn frames(follow: Follow) -> tokio::sync::mpsc::Receiver<String> {
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(256);
    tokio::spawn(async move {
        let mut lines = review_runs::Lines::of(follow);
        while let Some(line) = lines.next().await {
            if tx.send(sse::review_frame(&line)).await.is_err() {
                return;
            }
        }
        let _ = tx.send(END_FRAME.to_string()).await;
    });
    rx
}

pub async fn follow_handler(State(state): State<Arc<RemoteState>>, Query(query): Query<RunQuery>) -> Response {
    let id = match run_of(&state, query) {
        Ok(id) => id,
        Err(refusal) => return refusal.into_response(),
    };
    let Some(follow) = review_runs::follow(&id) else { return refused(StatusCode::NOT_FOUND, "no such review") };
    let stream = tokio_stream::wrappers::ReceiverStream::new(frames(follow));
    let body = Body::from_stream(futures_util::StreamExt::map(stream, Ok::<_, std::convert::Infallible>));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header("X-Accel-Buffering", "no")
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(cwd: &str, branch: Option<&str>) -> ReviewQuery {
        ReviewQuery { token: None, cwd: Some(cwd.into()), base: Some("main".into()), branch: branch.map(String::from), context: None, agents: None, terminal: None }
    }

    #[test]
    fn a_review_is_refused_without_a_project_or_with_an_unsafe_branch() {
        assert_eq!(spec_of(query("", None)).err(), Some("missing cwd"));
        assert_eq!(spec_of(query("/r", Some("--upload-pack=x"))).err(), Some("unsafe branch"));
        let spec = spec_of(query("/r", Some(""))).unwrap();
        assert_eq!(spec.branch, None, "an empty branch is the working tree");
    }

    #[tokio::test]
    async fn a_followed_review_replays_and_ends_once() {
        let follow = Follow { replay: vec!["[RUN:5]".into(), bento_review::stream::DONE.into()], live: None };
        let mut frames = frames(follow);
        assert!(frames.recv().await.unwrap().contains("\"run\""));
        assert_eq!(frames.recv().await.unwrap(), END_FRAME);
        assert!(frames.recv().await.is_none());
    }
}
