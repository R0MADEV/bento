//! The seam between the phone (or the web client) and the daemon: the real
//! router served on a free port and asked over a socket, the way the apps
//! ask it. The handlers' rules have their own tests; these check that what
//! travels is what the apps expect, and that nothing goes through without
//! the token or outside the shared tasks.

use std::sync::Arc;

use bento_core::PtyManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{router, RemoteState};

const TOKEN: &str = "seam-token";

/// The router on 127.0.0.1, on a port of its own; its address.
async fn serve() -> String {
    let app = router(Arc::new(RemoteState { manager: PtyManager::new(), token: TOKEN.into() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

/// One request as the apps send it; the status and the body.
async fn ask(addr: &str, method: &str, path: &str) -> (u16, String) {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let status = answer.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    let body = answer.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default();
    (status, body)
}

/// Every route that reads or changes something, as the apps call it.
const API: [(&str, &str); 14] = [
    ("GET", "/api/terminals"),
    ("POST", "/api/terminals"),
    ("DELETE", "/api/terminals/pty-1"),
    ("GET", "/api/tasks"),
    ("GET", "/api/tasks/changes?task=/r"),
    ("GET", "/api/tasks/changes/file?task=/r&path=a"),
    ("GET", "/api/jira/accounts"),
    ("GET", "/api/jira/board?account=a"),
    ("GET", "/api/jira/issue?account=a&key=A-1"),
    ("POST", "/api/jira/transition?account=a&key=A-1&transition=1"),
    ("POST", "/api/jira/comment?account=a&key=A-1"),
    ("POST", "/api/jira/choice?account=a"),
    ("GET", "/api/agents/sessions?task=/r"),
    ("POST", "/api/agents/resume?task=/r&agent=codex&session=s"),
];

#[tokio::test]
async fn nothing_is_answered_without_the_token() {
    let addr = serve().await;
    for (method, path) in API {
        let joiner = if path.contains('?') { '&' } else { '?' };
        assert_eq!(ask(&addr, method, path).await.0, 401, "{method} {path} without a token");
        assert_eq!(ask(&addr, method, &format!("{path}{joiner}token=wrong")).await.0, 401, "{method} {path} with a wrong token");
    }
}

#[tokio::test]
async fn the_terminals_come_as_the_list_the_apps_decode() {
    let addr = serve().await;

    let (status, body) = ask(&addr, "GET", &format!("/api/terminals?token={TOKEN}")).await;

    assert_eq!(status, 200);
    let listed: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(listed, serde_json::json!([]), "a daemon with no terminals lists none");
}

/// A path that comes over the network never makes git or the agents' files
/// be read outside the projects shared with the app.
#[tokio::test]
async fn a_folder_that_is_no_shared_task_is_not_read() {
    let addr = serve().await;
    let outside = "/etc";
    let reads = [
        ("GET", format!("/api/tasks/changes?task={outside}")),
        ("GET", format!("/api/tasks/changes/file?task={outside}&path=passwd")),
        ("GET", format!("/api/agents/sessions?task={outside}")),
        ("POST", format!("/api/agents/resume?task={outside}&agent=codex&session=s-1")),
    ];
    for (method, path) in reads {
        let (status, _) = ask(&addr, method, &format!("{path}&token={TOKEN}")).await;
        assert_eq!(status, 404, "{method} {path}");
    }
}

#[tokio::test]
async fn a_request_missing_what_it_needs_is_turned_down() {
    let addr = serve().await;
    for path in ["/api/agents/sessions", "/api/agents/resume", "/api/jira/issue"] {
        let method = if path.ends_with("resume") { "POST" } else { "GET" };
        let (status, _) = ask(&addr, method, &format!("{path}?token={TOKEN}")).await;
        assert_eq!(status, 400, "{method} {path}");
    }
}
