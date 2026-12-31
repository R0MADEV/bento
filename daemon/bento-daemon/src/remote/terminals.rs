//! Terminals over HTTP: listing, opening, renaming, closing them and the
//! WebSocket their bytes travel through. The PTYs are opened by `bento_core`; this
//! is the adapter. It came out of `remote/mod.rs`, which went over the size
//! budget with the router and the remote control inside.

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
    let tone = bento_core::activity::tone(activity, attention);
    TerminalSummary { id: info.id, title: info.title, cwd, branch, agent, scope: info.scope, activity, attention, tone }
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
// Renaming existed over the socket and not over HTTP, so from the phone a
// terminal kept whatever name it happened to get.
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
// The terminal profiles, so the phone can open with your shell and not
// with whichever one the daemon has at hand.
pub(super) async fn profiles(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(bento_core::profiles::list()).into_response()
}

/// Where to open the terminal the phone asks for: where it says, if it exists and is a
/// directory; otherwise, home. The path arrives over HTTP, so it's checked
/// here instead of handing it to the shell as-is.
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
    // By profile id and not by shell: that way what runs always comes from
    // something already saved, not from whatever arrives over the network.
    let shell = params
        .get("profile")
        .and_then(|id| bento_core::profiles::shell_of(id))
        .unwrap_or_else(|| std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()));
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    // Without this the phone could only open a shell at home, which is
    // no use for working on a project.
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
        env: crate::worktree_port::with_worktree_port(scope.as_deref(), Vec::new()),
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

/// The terminal's output, or what to tell a client of one that is gone: that
/// it ended, so it goes back to the list instead of trying again.
fn output_of(manager: &PtyManager, id: &str) -> Result<broadcast::Receiver<PtyEvent>, String> {
    manager.subscribe(id).ok_or_else(|| FromDaemon::Exit.text())
}

/// How often the phone is pinged, and how long it may say nothing at all
/// (its pongs included) before it is taken for gone.
const PING_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
const QUIET_LIMIT: std::time::Duration = std::time::Duration::from_secs(90);

async fn bridge(mut socket: WebSocket, manager: PtyManager, id: String) {
    let mut rx = match output_of(&manager, &id) {
        Ok(rx) => rx,
        Err(ended) => {
            let _ = socket.send(Message::Text(ended)).await;
            return;
        }
    };
    // The phone shows it now: it no longer calls for the user.
    manager.seen(&id);
    let (mut sender, mut receiver) = socket.split();

    // The size first: the replay only makes sense drawn at it.
    let size_message = |rows: u16, cols: u16| Message::Text(FromDaemon::Size { rows, cols }.text());
    let size_sent = match manager.size(&id) {
        Some((rows, cols)) => sender.send(size_message(rows, cols)).await.is_ok(),
        None => true,
    };
    if !size_sent {
        return;
    }

    let scrollback = manager.scrollback(&id).unwrap_or_default();
    if !scrollback.is_empty() && sender.send(Message::Text(scrollback)).await.is_err() {
        return;
    }

    let catching_up = manager.clone();
    let lagged_id = id.clone();
    let outgoing = tokio::spawn(async move {
        let mut ping = tokio::time::interval(PING_EVERY);
        // The event that ended the last merge, handled next.
        let mut held = None;
        loop {
            let event = match held.take() {
                Some(event) => event,
                None => tokio::select! {
                    event = rx.recv() => event,
                    _ = ping.tick() => {
                        if sender.send(Message::Ping(Vec::new())).await.is_err() { break; }
                        continue;
                    }
                },
            };
            match event {
                Ok(PtyEvent::Resized { rows, cols }) => {
                    if sender.send(size_message(rows, cols)).await.is_err() { break; }
                }
                Ok(PtyEvent::Output(text)) => {
                    let (text, next) = bento_core::gather::gather(text, &mut rx);
                    held = next;
                    if sender.send(Message::Text(text)).await.is_err() { break; }
                }
                Ok(PtyEvent::TitleChanged(value)) => {
                    if sender.send(Message::Text(FromDaemon::Title { value }.text())).await.is_err() { break; }
                }
                Ok(PtyEvent::Exit(_)) => {
                    let _ = sender.send(Message::Text(FromDaemon::Exit.text())).await;
                    break;
                }
                // Output went by without the phone: skipping it left a garbled
                // screen until the next full repaint, so it gets a reset and
                // the terminal as it is now.
                // Once for all it missed: a fast program would otherwise lap
                // it again while each catch-up was made.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    held = None;
                    rx = rx.resubscribe();
                    let Some(text) = catching_up.catch_up(&lagged_id) else { break };
                    if sender.send(Message::Text(text)).await.is_err() { break; }
                }
                Err(_) => break,
            }
        }
    });

    // The size this client asked for: typing takes it back when someone else
    // resized the terminal (`bento_core::pty::size_to_claim`).
    let mut own: Option<(u16, u16)> = None;
    // Its name for those asks: closed, the terminal goes back to the size of
    // the client still showing it (`bento_core::size_client`).
    let client = bento_core::size_client();
    // A phone that slept or lost its network says nothing more, not even to
    // the pings: after a while of that the bridge ends instead of holding the
    // terminal's output for it forever.
    // Also ends when the phone server is turned off (`remote::phone_sessions`).
    let mut server = super::phone_sessions();
    loop {
        let next = tokio::select! {
            next = tokio::time::timeout(QUIET_LIMIT, receiver.next()) => next,
            _ = server.changed() => break,
        };
        let Ok(Some(Ok(message))) = next else { break };
        match message {
            Message::Text(text) => match ToDaemon::read(&text) {
                Some(ToDaemon::Resize { rows, cols }) => {
                    own = Some((rows, cols));
                    let _ = manager.resize_for(&id, client, rows, cols);
                }
                None => type_in(&manager, &id, (client, own), text).await,
            },
            Message::Binary(bytes) => {
                if let Ok(text) = String::from_utf8(bytes) { type_in(&manager, &id, (client, own), text).await; }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    outgoing.abort();
    manager.leave_size_of(&id, client);
}
/// Types what the phone sent. The write waits on a blocking thread: a program
/// that doesn't read its input would otherwise hold a runtime thread.
async fn type_in(manager: &PtyManager, id: &str, (client, own): (u64, Option<(u16, u16)>), text: String) {
    if let Some((rows, cols)) = bento_core::size_to_claim(own, manager.size(id)) {
        let _ = manager.resize_for(id, client, rows, cols);
    }
    let manager = manager.clone();
    let id = id.to_string();
    let _ = tokio::task::spawn_blocking(move || manager.write(&id, &text)).await;
}

// ── /api/fs/dirs ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal that is gone (a reinstall, closed elsewhere) is said to
    /// have ended: a socket just dropped read as a working connection, and
    /// clients tried it again every second for as long as they stayed open.
    #[test]
    fn a_client_of_a_terminal_that_is_gone_is_told_it_ended() {
        let manager = PtyManager::new();
        let Err(said) = output_of(&manager, "pty-gone") else { panic!("there is no such terminal") };
        assert_eq!(said, FromDaemon::Exit.text());
    }

    #[test]
    fn a_new_terminal_opens_where_you_asked_when_that_place_exists() {
        let dir = std::env::temp_dir();
        let home = "/home/quien-sea".to_string();

        assert_eq!(open_cwd(Some(dir.to_string_lossy().to_string()), &home), dir.to_string_lossy());
    }

    #[test]
    fn and_falls_back_home_when_it_does_not() {
        // It arrives over HTTP: a made-up path, or a file, opens nothing odd.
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
        // It arrives over HTTP: only a real task takes the terminal.
        let (cwd, scope) = opening(Some("/no/es/tarea"), |_| false, None, "/home/quien-sea");

        assert_eq!((cwd.as_str(), scope), ("/home/quien-sea", None));
    }
}
