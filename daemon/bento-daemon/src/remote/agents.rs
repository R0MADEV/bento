//! A task's agents by HTTP: the sessions they left on disk in its folder, and
//! resuming one in a terminal docked to the task. The rules (where each agent
//! keeps its sessions, how it resumes) are `bento_sessions`', the ones the
//! app and the CLI use.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use bento_sessions::{AgentRecord, ResumeRefusal, Session};

use super::inventory::is_known_task;
use super::terminals::uuid_v4;
use super::wire::Opened;
use super::{authorized, Auth, RemoteState};

type Params = Query<HashMap<String, String>>;

/// Why a request is turned down.
type Refusal = (StatusCode, String);

/// GET /api/agents/sessions?task=<path>: the sessions agents left in the
/// task's folder, newest first.
pub(super) async fn sessions_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let Some(task) = params.get("task").cloned() else {
        return (StatusCode::BAD_REQUEST, "missing task").into_response();
    };
    // Off the async workers: knowing the task runs git, the sessions read disk.
    let listed = tokio::task::spawn_blocking(move || is_known_task(&task).then(|| bento_sessions::list(&task, None))).await;
    match listed {
        Ok(Some(sessions)) => Json::<Vec<Session>>(sessions).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no such task").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "could not read the sessions").into_response(),
    }
}

/// POST /api/agents/resume?task=&agent=&session=: resumes that session in a
/// terminal docked to the task, and answers with the terminal's id.
pub(super) async fn resume_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let asked = (params.get("task").cloned(), params.get("agent").cloned(), params.get("session").cloned());
    let (Some(task), Some(agent), Some(session)) = asked else {
        return (StatusCode::BAD_REQUEST, "missing task, agent or session").into_response();
    };
    let planned = tokio::task::spawn_blocking(move || {
        if !is_known_task(&task) {
            return Err((StatusCode::NOT_FOUND, "no such task".to_string()));
        }
        resume_plan(&task, &agent, &session).map(|(command, cwd)| (task, command, cwd))
    })
    .await;
    let (task, command, cwd) = match planned {
        Ok(Ok(plan)) => plan,
        Ok(Err(refusal)) => return refusal.into_response(),
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "could not resume").into_response(),
    };
    let opts = bento_core::OpenOptions {
        id: Some(format!("pty-mobile-{}", uuid_v4())),
        command: Some(command),
        cwd: Some(cwd),
        scope: Some(bento_core::task_scope(&task)),
        rows: 24,
        cols: 80,
        ..Default::default()
    };
    match state.manager.open(opts) {
        Ok((id, _)) => Json(Opened { id }).into_response(),
        Err(why) => (StatusCode::INTERNAL_SERVER_ERROR, why).into_response(),
    }
}

/// What to run to resume `session` of `agent` for `task`, and in which folder
/// (Claude's resumes only where its conversation is filed).
fn resume_plan(task: &str, agent: &str, session: &str) -> Result<(Vec<String>, String), Refusal> {
    let record = AgentRecord::to_resume(agent, Some(session.to_string()), None, task.to_string());
    let command = bento_sessions::resume_command(&record).map_err(refused)?;
    let cwd = bento_sessions::resume_folder(&record).unwrap_or_else(|| task.to_string());
    Ok((command, cwd))
}

fn refused(why: ResumeRefusal) -> Refusal {
    let status = match why {
        ResumeRefusal::NotSaved => StatusCode::NOT_FOUND,
        ResumeRefusal::InvalidId | ResumeRefusal::UnknownAgent => StatusCode::BAD_REQUEST,
    };
    (status, why.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_that_is_not_saved_is_not_found() {
        let refusal = resume_plan("/r/bento", "codex", "0199a1b2-c3d4-7e5f-8a9b-000000000000").expect_err("refused");
        assert_eq!(refusal.0, StatusCode::NOT_FOUND);
    }

    /// The id ends up on a command line: anything but a plain one is refused.
    #[test]
    fn a_session_id_that_is_not_plain_is_refused() {
        let refusal = resume_plan("/r/bento", "codex", "x; rm -rf ~").expect_err("refused");
        assert_eq!(refusal.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn an_agent_bento_cannot_resume_is_refused() {
        assert_eq!(resume_plan("/r/bento", "aider", "abc").expect_err("refused").0, StatusCode::BAD_REQUEST);
    }
}
