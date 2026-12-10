//! Las terminales por HTTP: listarlas, abrir, renombrar, cerrar y el
//! WebSocket por el que viajan sus bytes. Los PTY los abre `bento_core`; esto
//! es el adaptador. Salió de `remote/mod.rs`, que se pasaba del presupuesto de
//! tamaño con el router y el control remoto dentro.

use axum::{
    extract::{ws::{Message, WebSocket}, Path, Query, State, WebSocketUpgrade},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::Arc;

use bento_core::activity::Activity;
use bento_core::{PtyEvent, PtyManager};
use tokio::sync::broadcast;

use super::wire::{FromDaemon, Opened, TerminalSummary, ToDaemon};
use super::inventory::is_known_task;
use super::{authorized, branch_of, Auth, RemoteState};

/// The general terminals, or with `task` the ones docked to that task: a
/// terminal is listed only where it belongs (`bento_core::belongs`).
pub(super) async fn terminals(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let task = params.get("task").cloned();
    // Each terminal's branch is a git call: off the async workers, or one git
    // that hangs (a privacy prompt, a locked repo) stalls every other request.
    let manager = state.manager.clone();
    let listed = tokio::task::spawn_blocking(move || summaries(&manager, task.as_deref())).await;
    let Ok(list) = listed else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "could not list the terminals").into_response();
    };
    Json(list).into_response()
}

/// The terminals listed where `task` (none: the general ones) has them.
fn summaries(manager: &PtyManager, task: Option<&str>) -> Vec<TerminalSummary> {
    let mut listed = Vec::new();
    for info in manager.list() {
        if !bento_core::belongs(info.scope.as_deref(), task) {
            continue;
        }
        listed.push(summary(manager, info));
    }
    listed
}

/// One terminal as the clients list it. An agent's folder and branch win over
/// the ones the terminal was born in: it is what the app and the CLI show too.
fn summary(manager: &PtyManager, info: bento_core::PtyInfo) -> TerminalSummary {
    let agent = crate::agents::of(&info.id);
    let agent_cwd = agent.as_ref().and_then(|agent| agent.cwd.clone());
    let cwd = agent_cwd.unwrap_or_else(|| info.cwd.clone());
    let branch = branch_shown(agent.as_ref().and_then(|agent| agent.branch.clone()), &cwd);
    let (activity, attention) = manager.activity(&info.id).unwrap_or((Activity::Idle, None));
    let agent = agent.map(|agent| agent.agent);
    TerminalSummary { id: info.id, title: info.title, cwd, branch, agent, scope: info.scope, activity, attention }
}

/// The agent's branch, else the one checked out where the terminal is.
fn branch_shown(agent_branch: Option<String>, cwd: &str) -> Option<String> {
    if agent_branch.is_some() {
        return agent_branch;
    }
    if cwd.is_empty() {
        return None;
    }
    branch_of(cwd)
}

// PATCH /api/terminals/:id  (body: { title })
//
// Renombrar existía por el socket y no por HTTP, así que desde el teléfono una
// terminal se quedaba con el nombre que le tocara.
pub(super) async fn rename_terminal(
    State(state): State<Arc<RemoteState>>,
    Path(id): Path<String>,
    Query(auth): Query<Auth>,
    Json(body): Json<TitleBody>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let title = body.title.trim();
    if title.is_empty() {
        return (StatusCode::BAD_REQUEST, "empty title").into_response();
    }
    state.manager.set_title(&id, title);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
pub(super) struct TitleBody {
    pub(super) title: String,
}

pub(super) async fn kill_terminal(
    State(state): State<Arc<RemoteState>>,
    Path(id): Path<String>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    match state.manager.close(&id) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// GET /api/profiles
//
// Los perfiles de terminal, para que el móvil pueda abrir con tu shell y no
// con el que el daemon tenga a mano.
pub(super) async fn profiles(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(bento_core::profiles::list()).into_response()
}

/// Dónde abrir el terminal que pide el móvil: donde diga, si existe y es un
/// directorio; si no, en casa. La ruta llega por HTTP, así que se comprueba
/// aquí en vez de dársela al shell tal cual.
fn open_cwd(requested: Option<String>, home: &str) -> String {
    requested
        .filter(|path| !path.is_empty() && std::path::Path::new(path).is_dir())
        .unwrap_or_else(|| home.to_string())
}

/// Where a new terminal opens and what it is docked to: in a task (one the
/// daemon knows, `is_task`), in its folder and docked to it; otherwise where
/// asked, or home, docked to nothing.
fn opening(task: Option<&str>, is_task: impl Fn(&str) -> bool, cwd: Option<String>, home: &str) -> (String, Option<String>) {
    match task.filter(|path| is_task(path)) {
        Some(path) => (path.to_string(), Some(bento_core::task_scope(path))),
        None => (open_cwd(cwd, home), None),
    }
}

pub(super) async fn new_terminal(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    // Por id de perfil y no por shell: así lo que se ejecuta sale siempre de
    // algo que ya estaba guardado, no de lo que llegue por la red.
    let shell = params
        .get("profile")
        .and_then(|id| bento_core::profiles::shell_of(id))
        .unwrap_or_else(|| std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()));
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    // Sin esto el móvil solo sabía abrir una shell en casa, que para trabajar
    // en un proyecto no vale de nada.
    let task = params.get("task").cloned();
    // Knowing the task runs git over every shared repo: off the async workers,
    // or the other terminals' sockets stall meanwhile.
    let is_task = match task.clone() {
        Some(path) => tokio::task::spawn_blocking(move || is_known_task(&path)).await.unwrap_or(false),
        None => false,
    };
    let (cwd, scope) = opening(task.as_deref(), |_| is_task, params.get("cwd").cloned(), &home);
    let id = format!("pty-mobile-{}", uuid_v4());
    let opts = bento_core::OpenOptions {
        id: Some(id.clone()),
        shell: Some(shell),
        cwd: Some(cwd),
        scope,
        rows: 24,
        cols: 80,
        ..Default::default()
    };
    match state.manager.open(opts) {
        Ok((id, _)) => Json(Opened { id }).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

pub(super) fn uuid_v4() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_nanos();
    format!("{:08x}", t)
}

pub(super) async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<RemoteState>>,
    Path(id): Path<String>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let manager = state.manager.clone();
    ws.on_upgrade(move |socket| bridge(socket, manager, id))
}

async fn bridge(socket: WebSocket, manager: PtyManager, id: String) {
    let Some(mut rx) = manager.subscribe(&id) else { return };
    // The phone shows it now: it no longer calls for the user.
    manager.seen(&id);
    let (mut sender, mut receiver) = socket.split();

    // The size first: the replay only makes sense drawn at it.
    let size_message = |rows: u16, cols: u16| Message::Text(FromDaemon::Size { rows, cols }.text());
    if let Some((rows, cols)) = manager.size(&id) {
        if sender.send(size_message(rows, cols)).await.is_err() {
            return;
        }
    }

    if let Some(scrollback) = manager.scrollback(&id) {
        if !scrollback.is_empty() && sender.send(Message::Text(scrollback)).await.is_err() {
            return;
        }
    }

    let outgoing = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(PtyEvent::Resized { rows, cols }) => {
                    if sender.send(size_message(rows, cols)).await.is_err() { break; }
                }
                Ok(PtyEvent::Output(text)) => {
                    if sender.send(Message::Text(text)).await.is_err() { break; }
                }
                Ok(PtyEvent::TitleChanged(value)) => {
                    if sender.send(Message::Text(FromDaemon::Title { value }.text())).await.is_err() { break; }
                }
                Ok(PtyEvent::Exit(_)) => {
                    let _ = sender.send(Message::Text(FromDaemon::Exit.text())).await;
                    break;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });

    // The size this client asked for: typing takes it back when someone else
    // resized the terminal (`bento_core::pty::size_to_claim`).
    let mut own: Option<(u16, u16)> = None;
    let type_in = |own: Option<(u16, u16)>, text: &str| {
        if let Some((rows, cols)) = bento_core::size_to_claim(own, manager.size(&id)) {
            let _ = manager.resize(&id, rows, cols);
        }
        let _ = manager.write(&id, text);
    };
    while let Some(Ok(message)) = receiver.next().await {
        match message {
            Message::Text(text) => match ToDaemon::read(&text) {
                Some(ToDaemon::Resize { rows, cols }) => {
                    own = Some((rows, cols));
                    let _ = manager.resize(&id, rows, cols);
                }
                None => type_in(own, &text),
            },
            Message::Binary(bytes) => {
                if let Ok(text) = std::str::from_utf8(&bytes) { type_in(own, text); }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    outgoing.abort();
}
// ── /api/fs/dirs ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_terminal_opens_where_you_asked_when_that_place_exists() {
        let dir = std::env::temp_dir();
        let home = "/home/quien-sea".to_string();

        assert_eq!(open_cwd(Some(dir.to_string_lossy().to_string()), &home), dir.to_string_lossy());
    }

    #[test]
    fn and_falls_back_home_when_it_does_not() {
        // Llega por HTTP: una ruta inventada, o un fichero, no abre nada raro.
        let home = "/home/quien-sea".to_string();

        assert_eq!(open_cwd(Some("/no/existe/esto".into()), &home), home);
        assert_eq!(open_cwd(Some(String::new()), &home), home);
        assert_eq!(open_cwd(None, &home), home);
    }

    #[test]
    fn a_terminal_opened_in_a_task_opens_in_its_folder_docked_to_it() {
        let task = std::env::temp_dir().to_string_lossy().to_string();

        let (cwd, scope) = opening(Some(&task), |path| path == task, None, "/home/quien-sea");

        assert_eq!(cwd, task);
        assert_eq!(scope, Some(bento_core::task_scope(&task)));
    }

    #[test]
    fn a_task_the_daemon_does_not_know_opens_a_general_terminal() {
        // Llega por HTTP: solo una tarea de verdad se lleva la terminal.
        let (cwd, scope) = opening(Some("/no/es/tarea"), |_| false, None, "/home/quien-sea");

        assert_eq!((cwd.as_str(), scope), ("/home/quien-sea", None));
    }
}
