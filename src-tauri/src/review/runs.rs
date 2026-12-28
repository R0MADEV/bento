//! The daemon's reviews, from the desktop: launch one, list them, stop one,
//! launch it again, take it off the list, and hear when the list moves. The
//! daemon decides all of it (`review_runs` there); this only carries the
//! requests and the answers.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// How long to wait before listening again after the daemon went away.
const LISTEN_AGAIN_AFTER: Duration = Duration::from_secs(2);

/// One request, one answer: its data, or why the daemon refused it.
async fn call(request: Value) -> Result<Value, String> {
    let stream = bento_core::wire::connect(bento_core::daemon_process::addr()).await.map_err(|e| e.to_string())?;
    let (read_half, mut write_half) = stream.into_split();
    write_half.write_all(format!("{request}\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(read_half).lines();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        if let Some(answer) = answer_of(&line) {
            return answer;
        }
    }
    Err("the daemon closed the connection".into())
}

/// The answer a line carries, if it is the answer and not an event.
fn answer_of(line: &str) -> Option<Result<Value, String>> {
    let value: Value = serde_json::from_str(line).ok()?;
    let ok = value.get("ok").and_then(Value::as_bool)?;
    if !ok {
        let reason = value.get("error").and_then(Value::as_str).unwrap_or("daemon error");
        return Some(Err(reason.to_string()));
    }
    Some(Ok(value.get("data").cloned().unwrap_or(Value::Null)))
}

/// What a `review.runs` event carries for the list: the reviews by project
/// and the daemon's summary of them (null from a daemon that sends none).
fn overview_of(line: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("event").and_then(Value::as_str) != Some("review.runs") {
        return None;
    }
    let groups = value.get("groups")?.clone();
    let summary = value.get("summary").cloned().unwrap_or(Value::Null);
    Some(json!({ "groups": groups, "summary": summary }))
}

fn overview_request() -> Value {
    json!({ "id": "1", "cmd": "review.overview" })
}

fn subscribe_request() -> Value {
    json!({ "id": "1", "cmd": "review.runs_subscribe" })
}

/// Launches a review, or gives the same one already running: `{run_id,
/// fresh}`, and for one in terminals of the branch's task `{task,
/// terminals, error}`.
#[tauri::command]
pub async fn review_start(cwd: String, base: String, branch: Option<String>, agents: Vec<String>, context: String, in_terminal: Option<bool>) -> Result<Value, String> {
    call(start_request(&cwd, &base, branch.as_deref(), &agents, &context, in_terminal.unwrap_or(false))).await
}

/// What `review_start` asks the daemon.
fn start_request(cwd: &str, base: &str, branch: Option<&str>, agents: &[String], context: &str, in_terminal: bool) -> Value {
    json!({
        "id": "1", "cmd": "review.start", "cwd": cwd, "base": base,
        "branch": branch, "context": context, "agents": agents.join(","),
        "in_terminal": in_terminal,
    })
}

/// Every review by project, as Tasks lists the tasks, and how many are
/// finished and under way: `{groups, summary}`, all of it the daemon's.
#[tauri::command]
pub async fn review_overview() -> Result<Value, String> {
    call(overview_request()).await
}

/// Stops the review itself, on the daemon: its agents, not just this window.
#[tauri::command]
pub async fn review_cancel(id: String) -> Result<(), String> {
    call(json!({ "id": "1", "cmd": "review.cancel", "run_id": id })).await.map(|_| ())
}

#[tauri::command]
pub async fn review_relaunch(id: String) -> Result<Value, String> {
    call(json!({ "id": "1", "cmd": "review.relaunch", "run_id": id })).await
}

#[tauri::command]
pub async fn review_dismiss(id: String) -> Result<(), String> {
    call(json!({ "id": "1", "cmd": "review.dismiss", "run_id": id })).await.map(|_| ())
}

/// What deleting review `id`'s report asks the daemon.
fn forget_report_request(id: &str) -> Value {
    json!({ "id": "1", "cmd": "review.forget_report", "run_id": id })
}

/// Deletes the report of review `id` everywhere it is (history, its task's
/// `.bento-review/`, what it replays): its terminal stays.
#[tauri::command]
pub async fn review_forget_report(id: String) -> Result<(), String> {
    call(forget_report_request(&id)).await.map(|_| ())
}

/// Emits `review://overview` (`{groups, summary}`) each time the reviews
/// change, for as long as the app lives. Once: the panels opened later share it.
#[tauri::command]
pub async fn review_runs_watch(app: AppHandle) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        loop {
            let _ = listen(&app).await;
            tokio::time::sleep(LISTEN_AGAIN_AFTER).await;
        }
    });
}

/// Listens until the daemon goes. On (re)connecting it says the list once:
/// a daemon that restarted has moved its reviews on meanwhile.
async fn listen(app: &AppHandle) -> Result<(), String> {
    let stream = bento_core::wire::connect(bento_core::daemon_process::addr()).await.map_err(|e| e.to_string())?;
    let (read_half, mut write_half) = stream.into_split();
    write_half.write_all(format!("{}\n", subscribe_request()).as_bytes()).await.map_err(|e| e.to_string())?;
    if let Ok(overview) = call(overview_request()).await {
        let _ = app.emit("review://overview", overview);
    }
    let mut lines = BufReader::new(read_half).lines();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        if let Some(overview) = overview_of(&line) {
            let _ = app.emit("review://overview", overview);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_its_data_or_why_it_was_refused() {
        assert_eq!(answer_of(r#"{"id":"1","ok":true,"data":{"run_id":"7","fresh":true}}"#), Some(Ok(json!({ "run_id": "7", "fresh": true }))));
        assert_eq!(answer_of(r#"{"id":"1","ok":false,"error":"no such review"}"#), Some(Err("no such review".into())));
        assert_eq!(answer_of(r#"{"event":"review.runs","runs":[]}"#), None, "an event is not the answer");
    }

    #[test]
    fn a_review_in_terminals_is_asked_for_as_such() {
        let request = start_request("/r", "main", Some("feat/a"), &["claude".to_string(), "codex".to_string()], "", true);
        assert_eq!(request["in_terminal"], json!(true));
        assert_eq!(request["agents"], json!("claude,codex"));
        assert_eq!(start_request("/r", "main", None, &[], "", false)["in_terminal"], json!(false));
    }

    #[test]
    fn only_the_list_event_carries_the_overview() {
        let event = r#"{"event":"review.runs","runs":[{"id":"1"}],"groups":[{"project":"/r","name":"r","rows":[{"id":"1"}]}],"summary":{"done":0,"total":1,"live":1}}"#;
        assert_eq!(
            overview_of(event),
            Some(json!({ "groups": [{ "project": "/r", "name": "r", "rows": [{ "id": "1" }] }], "summary": { "done": 0, "total": 1, "live": 1 } }))
        );
        assert_eq!(overview_of(r#"{"event":"review.runs","runs":[]}"#), None, "an older daemon says no groups");
        assert_eq!(overview_of(r#"{"event":"terminal.activity"}"#), None);
        assert_eq!(overview_of("roto"), None);
    }

    #[test]
    fn a_daemon_without_a_summary_still_lists_its_groups() {
        let event = r#"{"event":"review.runs","runs":[],"groups":[]}"#;
        assert_eq!(overview_of(event), Some(json!({ "groups": [], "summary": null })));
    }

    /// Deleting a review's report deletes it everywhere: the daemon does it.
    #[test]
    fn a_report_is_deleted_by_its_review() {
        let request = forget_report_request("7");
        assert_eq!(request["cmd"], json!("review.forget_report"));
        assert_eq!(request["run_id"], json!("7"));
    }

    #[test]
    fn the_reviews_are_asked_for_by_project_with_their_summary() {
        assert_eq!(overview_request()["cmd"], json!("review.overview"));
    }

    #[test]
    fn the_list_is_listened_to_by_subscribing() {
        assert_eq!(subscribe_request()["cmd"], json!("review.runs_subscribe"));
    }
}
