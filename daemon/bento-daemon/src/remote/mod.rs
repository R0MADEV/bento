//! Phone remote: token-gated HTTP + WebSocket server that lets a browser (your
//! phone) attach to the daemon's terminals. Opt-in — only started when the
//! caller explicitly calls `RemoteControl::start`.

mod agents;
mod assets;
pub(crate) mod inventory;
mod jira;
pub(crate) mod review;
#[cfg(test)]
mod seam;
mod tailnet;
mod task_changes;
mod terminals;
mod wire;

use axum::{
    extract::{
        DefaultBodyLimit, Query, State,
    },
    http::StatusCode,
    response::{IntoResponse, Json},
    routing::{delete, get, post},
    Router,
};
use bento_core::PtyManager;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use tailnet::Tailnet;

use review::{
    review_pr_line_comments_handler, review_pr_reply_handler, review_pr_resolve_handler,
    review_pr_threads_handler, review_pr_resolved_handler,
    ask_handler, diff_lines_handler, diff_split_handler, file_filter_handler, file_tree_handler,
    delete_checkpoint_handler, get_checkpoint_handler, get_context_handler, get_viewed_handler, set_viewed_handler,
    list_checkpoints_handler, put_checkpoint_handler,
    review_base_handler, review_branches_handler, review_files_handler, review_file_handler, review_handler,
    review_pr_add_comment_handler, review_pr_comments_handler,
    review_pr_delete_comment_handler, review_pr_diff_handler,
    review_pr_submit_handler,
    review_pr_update_comment_handler, review_prs_handler,
};

// ── Public types ─────────────────────────────────────────────────────────────

#[derive(Clone, Serialize)]
pub struct RemoteInfo {
    pub running: bool,
    pub addr: String,
    pub token: String,
    pub url: String,
}

/// Bumped each time the phone server stops: every open phone session (a
/// terminal's WebSocket) listens and ends, or it outlived the server it came
/// through and could still be typed in.
fn sessions_epoch() -> &'static watch::Sender<u64> {
    static EPOCH: std::sync::OnceLock<watch::Sender<u64>> = std::sync::OnceLock::new();
    EPOCH.get_or_init(|| watch::channel(0).0)
}

/// What an open phone session waits on to end.
pub(super) fn phone_sessions() -> watch::Receiver<u64> {
    sessions_epoch().subscribe()
}

struct ActiveRemote {
    info: RemoteInfo,
    handle: JoinHandle<()>,
    /// Sending on this channel triggers axum's graceful shutdown, which closes
    /// the TcpListener and drains connections. We also abort() as a hard fallback.
    shutdown_tx: watch::Sender<bool>,
}

impl Drop for ActiveRemote {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        self.handle.abort();
    }
}

struct RemoteControlInner {
    active: Mutex<Option<ActiveRemote>>,
    /// Bumped by stop() and by each new start() attempt. A start() that sees
    /// the counter move after the async TCP bind knows a stop (or newer start)
    /// arrived while it was binding — it aborts without storing the new server.
    generation: AtomicU64,
}

impl Default for RemoteControlInner {
    fn default() -> Self {
        Self { active: Mutex::new(None), generation: AtomicU64::new(0) }
    }
}

/// Shared handle to the optional phone HTTP server. Clone-cheap (Arc inside).
#[derive(Clone)]
pub struct RemoteControl(Arc<RemoteControlInner>);

impl Default for RemoteControl {
    fn default() -> Self {
        Self(Arc::new(RemoteControlInner::default()))
    }
}

impl RemoteControl {
    pub async fn start(&self, manager: PtyManager, port: u16, token: Option<String>, use_tailscale: bool) -> Result<RemoteInfo, String> {
        {
            let guard = self.0.active.lock().unwrap();
            if let Some(active) = &*guard {
                if !active.handle.is_finished() {
                    return Ok(active.info.clone());
                }
            }
        }

        let gen = self.0.generation.fetch_add(1, Ordering::SeqCst);
        *self.0.active.lock().unwrap() = None;

        let token = token.unwrap_or_else(generate_token);
        let res = resolve_bind_ip(use_tailscale, tailnet::current(), local_ip());
        let bind_addr = format!("{}:{}", res.bind_host, port);
        let url = pairing_url(&res.display_ip, port, &token);
        let info = RemoteInfo {
            running: true,
            addr: format!("{}:{}", res.display_ip, port),
            token: token.clone(),
            url,
        };

        let listener = tokio::net::TcpListener::bind(&bind_addr)
            .await
            .map_err(|e| e.to_string())?;

        if self.0.generation.load(Ordering::SeqCst) != gen + 1 {
            return Ok(RemoteInfo { running: false, addr: String::new(), token: String::new(), url: String::new() });
        }

        let app = router(Arc::new(RemoteState { manager, token }));

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let log_addr = bind_addr.clone();
        let handle = tokio::spawn(async move {
            eprintln!("bento-daemon phone server on http://{log_addr}");
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|v| *v).await;
                })
                .await;
        });

        *self.0.active.lock().unwrap() = Some(ActiveRemote { info: info.clone(), handle, shutdown_tx });
        Ok(info)
    }

    pub fn stop(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        *self.0.active.lock().unwrap() = None;
        sessions_epoch().send_modify(|epoch| *epoch += 1);
    }

    pub fn status(&self) -> RemoteInfo {
        let mut guard = self.0.active.lock().unwrap();
        if let Some(active) = &*guard {
            if !active.handle.is_finished() {
                return active.info.clone();
            }
        }
        *guard = None;
        RemoteInfo { running: false, addr: String::new(), token: String::new(), url: String::new() }
    }
}

// ── Token generation ─────────────────────────────────────────────────────────

pub fn generate_token() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::getrandom(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ── IP detection ─────────────────────────────────────────────────────────────

struct BindResolution {
    bind_host: String,
    display_ip: String,
}

/// Where to listen and what the link calls the Mac. On the tailnet it listens
/// on its Tailscale address and is linked by its MagicDNS name when it has
/// one: iOS lets plain http through to *.ts.net but not to a bare 100.x.
fn resolve_bind_ip(use_tailscale: bool, tailnet: Option<Tailnet>, lan_ip: String) -> BindResolution {
    match (use_tailscale, tailnet) {
        (true, Some(Tailnet { ip, name })) => BindResolution { display_ip: name.unwrap_or_else(|| ip.clone()), bind_host: ip },
        _ => BindResolution { bind_host: lan_ip.clone(), display_ip: lan_ip },
    }
}

fn local_ip() -> String {
    use std::net::UdpSocket;
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| { s.connect("8.8.8.8:80")?; s.local_addr() })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}


// ── HTTP server state ─────────────────────────────────────────────────────────

/// Every route the phone and the web client use, on `state`'s terminals and
/// token. Apart from `start` so the tests can serve it as the phone sees it.
pub(super) fn router(state: Arc<RemoteState>) -> Router {
    Router::new()
            .merge(assets::routes())
            .route("/api/terminals", get(terminals::terminals))
            .route("/api/terminals", post(terminals::new_terminal))
            .route("/api/terminals/:id", delete(terminals::kill_terminal))
            .route("/api/terminals/:id", axum::routing::patch(terminals::rename_terminal))
            .route("/api/projects", get(inventory::projects_handler))
            .route("/api/profiles", get(terminals::profiles))
            .route("/api/tasks", get(inventory::tasks_handler))
            .route("/api/tasks/changes", get(task_changes::changes_handler))
            .route("/api/tasks/changes/file", get(task_changes::file_handler))
            .route("/api/jira/accounts", get(jira::accounts_handler))
            .route("/api/jira/boards", get(jira::boards_handler))
            .route("/api/jira/board", get(jira::board_handler))
            .route("/api/jira/issue", get(jira::issue_handler))
            .route("/api/jira/transition", post(jira::transition_handler))
            .route("/api/jira/comment", post(jira::comment_handler))
            .route("/api/jira/choice", post(jira::choice_handler))
            .route("/api/agents/sessions", get(agents::sessions_handler))
            .route("/api/agents/resume", post(agents::resume_handler))
            .route("/api/docker", get(inventory::docker_handler))
            .route("/api/fs/dirs", get(fs_dirs_handler))
            .route("/api/review", get(review_handler))
            .route("/api/review/branches", get(review_branches_handler))
            .route("/api/review/base", get(review_base_handler))
            .route("/api/review/files", get(review_files_handler))
            .route("/api/review/file", get(review_file_handler))
            .route("/api/review/prs", get(review_prs_handler))
            .route("/api/review/pr/diff", get(review_pr_diff_handler))
            // Already numbered: the page doesn't post the diff back to be numbered.
            .route("/api/review/pr/diff_lines", get(review::pr_diff_lines_handler))
            // The page sends a diff it already has; a whole PR can pass axum's 2 MB default.
            .route("/api/review/diff/lines", post(diff_lines_handler).layer(DefaultBodyLimit::max(64 * 1024 * 1024)))
            .route("/api/review/diff/split", post(diff_split_handler).layer(DefaultBodyLimit::max(64 * 1024 * 1024)))
            .route("/api/review/file_filter", post(file_filter_handler))
            .route("/api/review/file_tree", post(file_tree_handler))
            .route("/api/review/pr/comments", get(review_pr_comments_handler))
            // Conversations: read them under their line, reply and mark them
            // as settled, as on the desktop and in the CLI.
            .route("/api/review/pr/line_comments", get(review_pr_line_comments_handler))
            .route("/api/review/pr/threads", get(review_pr_threads_handler))
            .route("/api/review/pr/resolved", get(review_pr_resolved_handler))
            .route("/api/review/pr/resolve", post(review_pr_resolve_handler))
            .route("/api/review/pr/reply", post(review_pr_reply_handler))
            .route("/api/review/pr/comment", post(review_pr_add_comment_handler))
            .route("/api/review/pr/comment/:id", axum::routing::put(review_pr_update_comment_handler))
            .route("/api/review/pr/comment/:id", delete(review_pr_delete_comment_handler))
            .route("/api/review/ask", get(ask_handler))
            // The daemon's reviews, shared with the CLI and the desktop.
            .route("/api/review/runs", get(review::review_runs_http::list_handler))
            .route("/api/review/runs/groups", get(review::review_runs_http::groups_handler))
            .route("/api/review/runs/overview", get(review::review_runs_http::overview_handler))
            .route("/api/review/agents", get(review::review_runs_http::agents_handler))
            .route("/api/review/runs/start", post(review::review_runs_http::start_handler))
            .route("/api/review/runs/follow", get(review::review_runs_http::follow_handler))
            .route("/api/review/runs/cancel", post(review::review_runs_http::cancel_handler))
            .route("/api/review/runs/relaunch", post(review::review_runs_http::relaunch_handler))
            .route("/api/review/runs/dismiss", post(review::review_runs_http::dismiss_handler))
            .route("/api/review/runs/report", delete(review::review_runs_http::forget_report_handler))
        .route("/api/review/context", get(get_context_handler))
        .route("/api/review/viewed", get(get_viewed_handler))
        .route("/api/review/viewed", axum::routing::put(set_viewed_handler))
        .route("/api/review/checkpoints", get(list_checkpoints_handler))
        .route("/api/review/checkpoint", get(get_checkpoint_handler))
        .route("/api/review/checkpoint", axum::routing::put(put_checkpoint_handler))
        .route("/api/review/checkpoint", delete(delete_checkpoint_handler))
        .route("/api/review/pr/submit", post(review_pr_submit_handler))
            .route("/ws/:id", get(terminals::ws_handler))
        .with_state(state)
}

/// The link a phone is paired with, as the app takes it apart
/// (`mobile/contract/pairing.json`).
pub(crate) fn pairing_url(host: &str, port: u16, token: &str) -> String {
    format!("http://{host}:{port}/?token={token}")
}

#[derive(Clone)]
pub(super) struct RemoteState {
    pub manager: PtyManager,
    pub token: String,
}

#[derive(Deserialize)]
pub(super) struct Auth {
    pub token: Option<String>,
}

pub(super) fn authorized(state: &RemoteState, auth: &Auth) -> bool {
    !state.token.is_empty() && auth.token.as_deref() == Some(state.token.as_str())
}

// ── Handlers ──────────────────────────────────────────────────────────────────

/// The branch checked out in `cwd`, as the core reads it; none outside a repo
/// or on a detached HEAD.
pub(super) fn branch_of(cwd: &str) -> Option<String> {
    bento_review::vcs::current_branch(cwd).ok()
}

#[derive(Deserialize)]
struct FsDirsQuery {
    token: Option<String>,
    path: Option<String>,
}

async fn fs_dirs_handler(
    State(state): State<Arc<RemoteState>>,
    Query(q): Query<FsDirsQuery>,
) -> impl IntoResponse {
    if !authorized(&state, &Auth { token: q.token }) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let path = q.path.filter(|s| !s.is_empty()).unwrap_or(home);
    let current = std::path::Path::new(&path);
    let parent = current.parent().map(|p| p.to_string_lossy().into_owned());
    // Which folders and in what order is the core's (`bento_core::folders`).
    let dirs = bento_core::folders::subfolders(current, false);
    Json(json!({ "path": path, "dirs": dirs, "parent": parent })).into_response()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Turning the phone server off ended new connections only: a terminal
    /// already open on the phone stayed connected, and could still be typed in.
    #[tokio::test]
    async fn turning_the_phone_server_off_ends_its_open_sessions() {
        let mut sessions = phone_sessions();
        RemoteControl::default().stop();
        let ended = tokio::time::timeout(std::time::Duration::from_secs(1), sessions.changed()).await;
        assert!(matches!(ended, Ok(Ok(()))), "an open session was not told to end");
    }

    #[test]
    fn lan_mode_binds_to_lan_ip_only() {
        let r = resolve_bind_ip(false, Some(tailnet()), "192.168.1.10".into());
        assert_eq!(r.bind_host, "192.168.1.10");
        assert_eq!(r.display_ip, "192.168.1.10");
    }

    #[test]
    fn tailscale_mode_binds_to_tailscale_ip() {
        let r = resolve_bind_ip(true, Some(Tailnet { ip: "100.64.0.1".into(), name: None }), "192.168.1.10".into());
        assert_eq!(r.bind_host, "100.64.0.1");
        assert_eq!(r.display_ip, "100.64.0.1");
    }

    /// iOS refuses plain http to a bare 100.x address but lets it through to
    /// *.ts.net (the app's Info.plist), so the link names the Mac by MagicDNS.
    #[test]
    fn tailscale_mode_links_by_the_macs_magicdns_name_when_it_has_one() {
        let r = resolve_bind_ip(true, Some(tailnet()), "192.168.1.10".into());
        assert_eq!(r.bind_host, "100.64.0.1");
        assert_eq!(r.display_ip, "mac.tail1234.ts.net");
    }

    fn tailnet() -> Tailnet {
        Tailnet { ip: "100.64.0.1".into(), name: Some("mac.tail1234.ts.net".into()) }
    }

    #[test]
    fn tailscale_mode_falls_back_to_lan_when_unavailable() {
        let r = resolve_bind_ip(true, None, "192.168.1.10".into());
        assert_eq!(r.bind_host, "192.168.1.10");
        assert_eq!(r.display_ip, "192.168.1.10");
    }

}
