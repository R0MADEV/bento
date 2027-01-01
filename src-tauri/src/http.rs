//! HTTP requests made from Rust instead of the WebView: the HTTP panel
//! needs arbitrary methods and headers, and large downloads (the iptv-org
//! API weighs tens of MB) do not fit within the WebView's limits.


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

#[derive(serde::Serialize)]
pub struct HttpResponse {
    status: u16,
    status_text: String,
    headers: Vec<(String, String)>,
    body: String,
}

// General HTTP request for the HTTP-client panel (any method, headers, body).
#[tauri::command]
pub async fn http_request(
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<HttpResponse, String> {
    let m =
        reqwest::Method::from_bytes(method.to_uppercase().as_bytes()).map_err(|e| e.to_string())?;
    let mut req = reqwest::Client::new().request(m, &url);
    for (k, v) in &headers {
        if !k.is_empty() {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    if let Some(b) = body {
        if !b.is_empty() {
            req = req.body(b);
        }
    }
    let res = req.send().await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let status_text = res.status().canonical_reason().unwrap_or("").to_string();
    let resp_headers = res
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let body = res.text().await.map_err(|e| e.to_string())?;
    Ok(HttpResponse {
        status,
        status_text,
        headers: resp_headers,
        body,
    })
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
