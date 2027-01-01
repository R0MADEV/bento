//! HTTP from Rust instead of the WebView: the HTTP client panel asks the
//! core (`bento_review::http_request`, the daemon for what it reaches), and
//! large downloads (the iptv-org API weighs tens of MB) do not fit within
//! the WebView's limits.


// HTTP download from the Rust backend: avoids the WebView's limits with large
// files (the iptv-org API weighs tens of MB).
#[tauri::command]
pub async fn http_get(url: String) -> Result<String, String> {
    let res = reqwest::get(&url).await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    res.text().await.map_err(|e| e.to_string())
}

// Fetch a URL with auth headers and return the body as a base64-encoded data URL.
// Used for binary assets (images) that require authentication and can't be loaded
// via a plain <img src> tag in the WebView.
#[tauri::command]
pub async fn http_fetch_base64(
    url: String,
    headers: Vec<(String, String)>,
) -> Result<String, String> {
    let mut req = reqwest::Client::new().get(&url);
    for (k, v) in &headers {
        if !k.is_empty() {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    let res = req.send().await.map_err(|e| e.to_string())?;
    let mime = res.headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .split(';').next().unwrap_or("image/jpeg")
        .to_string();
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", mime, b64))
}

/// The project's environments as every client asks the daemon for them
/// (`http.environments`): main and each worktree, with what each serves now.
#[tauri::command]
pub async fn http_environments(repo: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let request = serde_json::json!({ "cmd": "http.environments", "cwd": repo });
    daemon.request_within(request, ENVIRONMENTS_WAIT).await
}

// Each environment's pages are looked up in Docker and its terminals' ports.
const ENVIRONMENTS_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The spec the service at `url` serves, looked for where frameworks put it
/// (`http.discover`); null when it serves none.
#[tauri::command]
pub async fn http_discover(url: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let request = serde_json::json!({ "cmd": "http.discover", "data": url });
    daemon.request_within(request, DISCOVER_WAIT).await
}

/// The spec at `url` (`http.import`).
#[tauri::command]
pub async fn http_import(url: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let request = serde_json::json!({ "cmd": "http.import", "data": url });
    daemon.request_within(request, DISCOVER_WAIT).await
}

// Every address a framework may serve its spec at, tried in turn.
const DISCOVER_WAIT: std::time::Duration = std::time::Duration::from_secs(90);

/// The project's collections (`http.collections`), shared by main and its worktrees.
#[tauri::command]
pub async fn http_collections(project: String, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    daemon.request_within(serde_json::json!({ "cmd": "http.collections", "cwd": project }), COLLECTIONS_WAIT).await
}

/// Changes the project's collections (`http.collection_save`, `http.collections_migrate`,
/// `http.collection_remove`, `http.collection_rename`) and gives them back.
#[tauri::command]
pub async fn http_collections_change(
    project: String,
    change: String,
    data: String,
    name: Option<String>,
    daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>,
) -> Result<serde_json::Value, String> {
    let cmd = format!("http.{change}");
    daemon.request_within(serde_json::json!({ "cmd": cmd, "cwd": project, "data": data, "title": name }), COLLECTIONS_WAIT).await
}

// Read and written on this machine: a slower answer means the daemon is stuck.
const COLLECTIONS_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A request sent as every client sends it (`http.send`): `{ Ok: response }`,
/// or `{ Err: why }` when it was not sent or failed.
#[tauri::command]
pub async fn http_send(request: bento_review::http_request::HttpRequest, daemon: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>) -> Result<serde_json::Value, String> {
    let data = serde_json::to_string(&request).map_err(|e| e.to_string())?;
    daemon.request_within(serde_json::json!({ "cmd": "http.send", "data": data }), SEND_WAIT).await
}

// The core waits a minute for an answer; this a little longer.
const SEND_WAIT: std::time::Duration = std::time::Duration::from_secs(70);

/// `path` at the environment's `base` (`bento_review::http_request::join`).
#[tauri::command]
pub fn http_join(base: String, path: String) -> String {
    bento_review::http_request::join(&base, &path)
}

/// `url` moved from the base `from` to `to`, its path kept.
#[tauri::command]
pub fn http_rebase(url: String, from: String, to: String) -> String {
    bento_review::http_request::rebase(&url, &from, &to)
}

/// The headers typed with `line` added, unless one of its name is there.
#[tauri::command]
pub fn http_with_header(text: String, line: String) -> String {
    bento_review::http_request::with_header(&text, &line)
}

/// A JSON body indented; any other as it is.
#[tauri::command]
pub fn http_pretty(body: String) -> String {
    bento_review::http_request::pretty(&body)
}

/// The environment and service picked among those listed.
#[tauri::command]
pub fn http_choose(
    environments: Vec<bento_review::http_envs::HttpEnvironment>,
    environment: Option<String>,
    service: Option<String>,
) -> bento_review::http_request::HttpChoice {
    bento_review::http_request::choose(&environments, environment.as_deref(), service.as_deref())
}
