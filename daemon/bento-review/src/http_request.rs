//! A request of the HTTP client, from what is typed to what came back: its
//! headers read from `Name: value` lines, its path joined to the environment
//! picked (or moved to another), its `{parameters}` checked, and it sent.
//! Every client asks this, so a request reads and goes the same everywhere.

use serde::{Deserialize, Serialize};

use crate::http_envs::{HttpEnvironment, HttpService};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    /// As typed: one `Name: value` per line.
    pub headers: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    /// Indented when it is JSON.
    pub body: String,
}

/// Why a request was not sent or got no answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase", tag = "kind", content = "detail")]
pub enum SendError {
    /// `{parameters}` of its URL still to fill.
    MissingParams(Vec<String>),
    /// What the connection said.
    Failed(String),
}

/// The environment and service picked in `environments`: the ones named,
/// else the first environment and its first service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct HttpChoice {
    pub environment: Option<HttpEnvironment>,
    pub service: Option<HttpService>,
}

/// The headers typed, one `Name: value` per line (split at the first colon);
/// a line without a name is skipped.
pub fn parse_headers(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else { continue };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        pairs.push((name.to_string(), value.trim().to_string()));
    }
    pairs
}

/// `text` with the header `line` added, unless one of that name is there.
pub fn with_header(text: &str, line: &str) -> String {
    let name = line.split_once(':').map(|(name, _)| name).unwrap_or(line).trim();
    for (existing, _) in parse_headers(text) {
        if existing.eq_ignore_ascii_case(name) {
            return text.to_string();
        }
    }
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return line.to_string();
    }
    format!("{trimmed}\n{line}")
}

/// The `{parameters}` of `url` still to fill.
pub fn url_params(url: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = url;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        found.push(after[..close].to_string());
        rest = &after[close + 1..];
    }
    found
}

/// A JSON body indented; any other as it came.
pub fn pretty(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else { return body.to_string() };
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| body.to_string())
}

/// `path` at the environment's `base`, with one slash between them.
pub fn join(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    let path = path.trim_start_matches('/');
    format!("{base}/{path}")
}

/// `url` sent to `to` instead of `from`, its path kept. One to another
/// place, or to a port that only starts like `from`'s, stays as it is.
pub fn rebase(url: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return url.to_string();
    }
    let Some(rest) = url.strip_prefix(from) else { return url.to_string() };
    let continues_the_base = !rest.is_empty() && !rest.starts_with(['/', '?', '#']);
    if continues_the_base {
        return url.to_string();
    }
    format!("{to}{rest}")
}

/// The environment and service picked in `environments`: the ones named,
/// else the first environment and its first service.
pub fn choose(environments: &[HttpEnvironment], environment: Option<&str>, service: Option<&str>) -> HttpChoice {
    let named = environments.iter().find(|each| Some(each.path.as_str()) == environment);
    let Some(picked) = named.or(environments.first()) else { return HttpChoice { environment: None, service: None } };
    let service_named = picked.services.iter().find(|each| Some(each.service.as_str()) == service);
    let service = service_named.or(picked.services.first()).cloned();
    HttpChoice { environment: Some(picked.clone()), service }
}

/// How long a request is waited for.
const SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Sends `request` and gives back what came. Not with `{parameters}` to
/// fill. On its own thread, so a blocking client never runs inside the
/// daemon's async runtime; a service on this machine may use a certificate
/// of its own (`openapi::is_this_machine`).
pub fn send(request: &HttpRequest) -> Result<HttpResponse, SendError> {
    let missing = url_params(&request.url);
    if !missing.is_empty() {
        return Err(SendError::MissingParams(missing));
    }
    let request = request.clone();
    let sending = std::thread::spawn(move || send_now(&request));
    sending.join().unwrap_or_else(|_| Err(SendError::Failed("the request stopped".into())))
}

fn send_now(request: &HttpRequest) -> Result<HttpResponse, SendError> {
    let failed = |error: reqwest::Error| SendError::Failed(error.to_string());
    let method = reqwest::Method::from_bytes(request.method.trim().to_uppercase().as_bytes()).map_err(|e| SendError::Failed(e.to_string()))?;
    let client = reqwest::blocking::Client::builder()
        .timeout(SEND_TIMEOUT)
        .danger_accept_invalid_certs(crate::openapi::is_this_machine(&request.url))
        .build()
        .map_err(failed)?;
    let mut sending = client.request(method, request.url.trim());
    for (name, value) in parse_headers(&request.headers) {
        sending = sending.header(name, value);
    }
    if !request.body.is_empty() {
        sending = sending.body(request.body.clone());
    }
    let response = sending.send().map_err(failed)?;
    let status = response.status();
    let mut headers = Vec::new();
    for (name, value) in response.headers() {
        headers.push((name.to_string(), value.to_str().unwrap_or("").to_string()));
    }
    let body = response.text().map_err(failed)?;
    Ok(HttpResponse { status: status.as_u16(), status_text: status.canonical_reason().unwrap_or("").to_string(), headers, body: pretty(&body) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree_origin::Origin;

    fn service(name: &str, base: &str) -> HttpService {
        HttpService { service: name.into(), url: format!("{base}/"), base: base.into() }
    }

    fn environment(path: &str, services: Vec<HttpService>) -> HttpEnvironment {
        HttpEnvironment { path: path.into(), branch: None, is_main: false, origin: Origin::Task, services }
    }

    #[test]
    fn headers_are_read_from_name_value_lines() {
        let read = parse_headers("Content-Type: application/json\n  A : 1 \n\nnope\nX-Time: 10:30:00\n: empty");
        let expected = [("Content-Type", "application/json"), ("A", "1"), ("X-Time", "10:30:00")];
        let expected: Vec<(String, String)> = expected.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(read, expected);
        assert!(parse_headers("").is_empty());
    }

    #[test]
    fn a_header_is_added_once_whatever_its_case() {
        assert_eq!(with_header("", "Accept: application/json"), "Accept: application/json");
        assert_eq!(with_header("A: 1\n", "B: 2"), "A: 1\nB: 2");
        assert_eq!(with_header("content-type: text/plain", "Content-Type: application/json"), "content-type: text/plain");
    }

    #[test]
    fn the_parameters_left_to_fill_are_those_in_braces() {
        assert_eq!(url_params("https://x.com/pet/{petId}/img/{imgId}"), ["petId", "imgId"]);
        assert!(url_params("https://x.com/pets").is_empty());
    }

    #[test]
    fn a_json_body_is_indented_and_any_other_left_as_it_came() {
        assert_eq!(pretty("{\"a\":1}"), "{\n  \"a\": 1\n}");
        assert_eq!(pretty("<html>hi</html>"), "<html>hi</html>");
        assert_eq!(pretty(""), "");
    }

    #[test]
    fn a_path_is_joined_to_its_environment_with_one_slash() {
        assert_eq!(join("http://localhost:20225", "/aps/api/users"), "http://localhost:20225/aps/api/users");
        assert_eq!(join("http://localhost:20225/", "/aps/api/users"), "http://localhost:20225/aps/api/users");
        assert_eq!(join("http://localhost:20225", "aps/api/users"), "http://localhost:20225/aps/api/users");
        assert_eq!(join("", "/x"), "/x");
    }

    #[test]
    fn a_request_moves_to_another_environment_keeping_its_path() {
        assert_eq!(rebase("http://localhost:3000/aps/api/users?x=1", "http://localhost:3000", "http://localhost:20225"), "http://localhost:20225/aps/api/users?x=1");
        assert_eq!(rebase("http://localhost:3000", "http://localhost:3000", "https://localhost:20223"), "https://localhost:20223");
    }

    #[test]
    fn a_request_to_somewhere_else_stays() {
        assert_eq!(rebase("https://api.example.com/u", "http://localhost:3000", "http://localhost:20225"), "https://api.example.com/u");
        assert_eq!(rebase("http://localhost:30001/a", "http://localhost:3000", "http://localhost:20225"), "http://localhost:30001/a", "port 30001 is not 3000");
        assert_eq!(rebase("http://localhost:3000/a", "", "http://localhost:20225"), "http://localhost:3000/a");
    }

    #[test]
    fn the_environment_and_service_named_are_picked_else_the_first() {
        let environments = [
            environment("/r/aps", vec![service("client", "http://localhost:3000")]),
            environment("/r/aps.worktrees/feat", vec![service("php-fpm", "https://localhost:20223"), service("client", "http://localhost:20225")]),
            environment("/r/aps.worktrees/stopped", vec![]),
        ];
        let kept = choose(&environments, Some("/r/aps.worktrees/feat"), Some("client"));
        assert_eq!(kept.environment.map(|e| e.path), Some("/r/aps.worktrees/feat".into()));
        assert_eq!(kept.service.map(|s| s.base), Some("http://localhost:20225".into()));
        let first = choose(&environments, Some("/r/gone"), Some("mbaas"));
        assert_eq!(first.environment.map(|e| e.path), Some("/r/aps".into()));
        assert_eq!(first.service.map(|s| s.service), Some("client".into()));
        let stopped = choose(&environments, Some("/r/aps.worktrees/stopped"), Some("client"));
        assert!(stopped.service.is_none());
        assert_eq!(choose(&[], None, None), HttpChoice { environment: None, service: None });
    }

    #[test]
    fn a_url_with_parameters_to_fill_is_not_sent() {
        let request = HttpRequest { method: "GET".into(), url: "http://127.0.0.1:9/users/{id}".into(), headers: String::new(), body: String::new() };
        assert_eq!(send(&request), Err(SendError::MissingParams(vec!["id".into()])));
    }

    #[test]
    fn a_service_that_does_not_answer_says_why() {
        let request = HttpRequest { method: "GET".into(), url: "http://127.0.0.1:9/".into(), headers: String::new(), body: String::new() };
        assert!(matches!(send(&request), Err(SendError::Failed(reason)) if !reason.is_empty()));
    }
}
