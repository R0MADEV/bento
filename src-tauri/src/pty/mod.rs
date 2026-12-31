//! The terminal commands the app exposes. The real PTY lives in the daemon
//! (`bento-core`); this only talks to it through `client`.

mod client;
mod output_batch;
mod subscribed;

pub use client::PtyManager;

use std::sync::Arc;

use serde_json::{json, Value};
use tauri::Emitter;

#[tauri::command]
pub async fn pty_spawn(
    id: String,
    #[allow(unused_variables)] shell: String,
    rows: u16,
    cols: u16,
    cwd: Option<String>,
    command: Option<Vec<String>>,
    title: Option<String>,
    // The worktree whose docked terminal this is; none for a general one.
    task: Option<String>,
    state: tauri::State<'_, Arc<PtyManager>>,
) -> Result<bool, String> {
    let manager = state.inner().clone();
    let open = json!({
        "cmd": "terminal.open",
        "pty_id": id,
        "title": title,
        "scope": task.as_deref().map(bento_core::task_scope),
        "command": command,
        "cwd": cwd,
        "rows": rows,
        "cols": cols,
    });
    let data = manager.request(open).await?;
    let reattached = data.get("reattached").and_then(Value::as_bool).unwrap_or(false);
    manager.send(subscribed::subscribe_line(&id))?;
    manager.subscribed.follow(&id);
    Ok(reattached)
}

#[tauri::command]
pub fn pty_set_title(id: String, title: String, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.send(json!({ "cmd": "terminal.set_title", "pty_id": id, "title": title }).to_string())
}

#[derive(serde::Serialize)]
pub struct PtyInfo {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub scope: Option<String>,
    /// `working`, `waiting` or `idle`, and why it calls for the user
    /// (`bento_core::activity`, worked out in the daemon for every client).
    pub activity: String,
    pub attention: Option<String>,
}

/// The scope a task's docked terminal carries, from the one function every
/// client builds it with.
#[tauri::command]
pub fn task_scope(path: String) -> String {
    bento_core::task_scope(&path)
}

#[tauri::command]
pub async fn pty_list(state: tauri::State<'_, Arc<PtyManager>>) -> Result<Vec<PtyInfo>, String> {
    let data = state.request(json!({ "cmd": "terminals.list" })).await?;
    let list = data.as_array().cloned().unwrap_or_default();
    Ok(list.into_iter().map(|v| PtyInfo {
        id:    v.get("pty_id").and_then(Value::as_str).unwrap_or("").to_string(),
        title: v.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        cwd:   v.get("cwd").and_then(Value::as_str).unwrap_or("").to_string(),
        scope: v.get("scope").and_then(Value::as_str).map(str::to_string),
        activity: v.get("activity").and_then(Value::as_str).unwrap_or("idle").to_string(),
        attention: v.get("attention").and_then(Value::as_str).map(str::to_string),
    }).collect())
}

/// The agents at work in each of these tasks (their folders), by task, with
/// what they are doing: worked out in the daemon for every client.
#[tauri::command]
pub async fn task_agents(paths: Vec<String>, state: tauri::State<'_, Arc<PtyManager>>) -> Result<Value, String> {
    state.request(json!({ "cmd": "tasks.agents", "paths": paths })).await
}

/// A project's tasks with everything their rows show (`tasks.overview`),
/// counted against `base` on origin, or the repo's default branch.
#[tauri::command]
pub async fn task_overview(repo: String, base: Option<String>, state: tauri::State<'_, Arc<PtyManager>>) -> Result<Value, String> {
    state.request(json!({ "cmd": "tasks.overview", "cwd": repo, "base": base })).await
}

/// The agent a terminal is running (`{ agent, sessionId, configDir, cwd }`), or
/// null while it's just the shell.
#[tauri::command]
pub async fn pty_agent(id: String, state: tauri::State<'_, Arc<PtyManager>>) -> Result<Value, String> {
    state.request(json!({ "cmd": "terminal.agent", "pty_id": id })).await
}

/// The user is looking at this terminal: it no longer calls for them, in any client.
#[tauri::command]
pub fn pty_seen(id: String, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.send(json!({ "cmd": "terminal.seen", "pty_id": id }).to_string())
}

#[tauri::command]
pub fn pty_write(id: String, data: String, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.send(json!({ "cmd": "terminal.write", "pty_id": id, "data": data }).to_string())
}

/// xterm painted `chars` (UTF-16 units) of this terminal's output.
#[tauri::command]
pub fn pty_ack(id: String, chars: u64, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.send(json!({ "cmd": "terminal.ack", "pty_id": id, "chars": chars }).to_string())
}

#[tauri::command]
pub fn pty_resize(id: String, rows: u16, cols: u16, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.send(json!({ "cmd": "terminal.resize", "pty_id": id, "rows": rows, "cols": cols }).to_string())
}

/// A panel stops drawing a terminal without killing it: it keeps running in
/// the daemon, and a later `pty_spawn` or `pty_follow` with its id draws it
/// again. The connection unsubscribes once no panel follows it.
#[tauri::command]
pub fn pty_detach(id: String, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    if !state.subscribed.unfollow(&id) {
        return Ok(());
    }
    state.send(json!({ "cmd": "terminal.unsubscribe", "pty_id": id }).to_string())
}

/// A panel draws again a terminal it let go of with `pty_detach`. When no
/// other panel followed it, the daemon replays its scrollback: the panels
/// showing it are cleared first, or it would be painted twice.
#[tauri::command]
pub fn pty_follow(id: String, app: tauri::AppHandle, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    if !state.subscribed.follow(&id) {
        return Ok(());
    }
    let _ = app.emit(&format!("pty-reset-{id}"), ());
    state.send(subscribed::subscribe_line(&id))
}

#[tauri::command]
pub fn pty_kill(id: String, state: tauri::State<Arc<PtyManager>>) -> Result<(), String> {
    state.subscribed.forget(&id);
    state.send(json!({ "cmd": "terminal.close", "pty_id": id }).to_string())
}

#[derive(serde::Serialize)]
pub struct RemoteStatus {
    pub running: bool,
    pub url: Option<String>,
    pub token: Option<String>,
    pub addr: Option<String>,
}

#[tauri::command]
pub async fn remote_start(
    port: Option<u16>,
    token: Option<String>,
    use_tailscale: Option<bool>,
    state: tauri::State<'_, Arc<PtyManager>>,
) -> Result<RemoteStatus, String> {
    let data = state.request(json!({ "cmd": "remote.start", "port": port.unwrap_or(7879), "token": token, "use_tailscale": use_tailscale.unwrap_or(false) })).await?;
    Ok(RemoteStatus {
        running: data.get("running").and_then(Value::as_bool).unwrap_or(true),
        url:   data.get("url").and_then(Value::as_str).map(String::from),
        token: data.get("token").and_then(Value::as_str).map(String::from),
        addr:  data.get("addr").and_then(Value::as_str).map(String::from),
    })
}

#[tauri::command]
pub async fn remote_stop(state: tauri::State<'_, Arc<PtyManager>>) -> Result<(), String> {
    state.request(json!({ "cmd": "remote.stop" })).await.map(|_| ())
}

#[tauri::command]
pub async fn remote_status(state: tauri::State<'_, Arc<PtyManager>>) -> Result<RemoteStatus, String> {
    let data = state.request(json!({ "cmd": "remote.status" })).await?;
    Ok(RemoteStatus {
        running: data.get("running").and_then(Value::as_bool).unwrap_or(false),
        url:   data.get("url").and_then(Value::as_str).map(String::from),
        token: data.get("token").and_then(Value::as_str).map(String::from),
        addr:  data.get("addr").and_then(Value::as_str).map(String::from),
    })
}
/// `Command::new("tailscale")` relies on PATH, but a GUI-launched macOS app
/// (Finder/Launchpad/Dock) gets launchd's minimal PATH — `/usr/bin:/bin:/usr/sbin:/sbin` —
/// which doesn't include where the CLI actually lives, so the plain name is
/// never found there. Check the well-known install locations directly first.
fn tailscale_binary() -> std::path::PathBuf {
    for candidate in ["/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale"] {
        if std::path::Path::new(candidate).exists() {
            return candidate.into();
        }
    }
    "tailscale".into()
}

#[tauri::command(async)]
pub fn tailscale_detect() -> Option<String> {
    let output = std::process::Command::new(tailscale_binary())
        .args(["ip", "-4"])
        .output()
        .ok()?;
    let ip = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && !ip.is_empty() { Some(ip) } else { None }
}
