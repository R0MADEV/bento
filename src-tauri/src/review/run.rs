//! Running a review from the desktop app.
//!
//! Like the CLI and the phone client, this goes through the daemon rather than
//! running the engine in-process: the review then belongs to the daemon, so it
//! survives closing the app and is visible from the TUI. All three speak the
//! same `review.run` command and parse its stream with the same code
//! (`bento_review::stream`).

use bento_review::stream::{parse_ipc_line, IpcLine, StreamLine};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

fn daemon_addr() -> String {
    bento_core::daemon_process::addr()
}

/// The connection of every review in flight. Dropping it closes the socket,
/// which is what the daemon reads as "cancel this run" — the agents are
/// killed rather than left running for a stream nobody reads.
///
/// Holds the `AbortHandle` rather than the task itself: the task is awaited by
/// whoever emits `done`, so cancelling cuts the connection without taking that
/// last event down with it.
fn running() -> &'static Mutex<HashMap<String, tokio::task::AbortHandle>> {
    static RUNNING: OnceLock<Mutex<HashMap<String, tokio::task::AbortHandle>>> = OnceLock::new();
    RUNNING.get_or_init(Default::default)
}

fn emit(app: &AppHandle, id: &str, kind: &str, payload: serde_json::Value) {
    let _ = app.emit(&format!("review://{kind}:{id}"), payload);
}

/// Stops a review. Unknown ids are not an error: a run that already finished
/// is already stopped.
#[tauri::command]
pub fn review_cancel(id: String) {
    if let Some(task) = running().lock().ok().and_then(|mut runs| runs.remove(&id)) {
        task.abort();
    }
}

/// Starts a review on the daemon and streams its events to the frontend.
/// Returns as soon as it is running; the frontend follows `review://…:{id}`.
#[tauri::command]
pub async fn review_run(
    app: AppHandle,
    id: String,
    cwd: String,
    base: String,
    branch: Option<String>,
    agents: Vec<String>,
    context: String,
) -> Result<(), String> {
    let request = json!({
        "id": "1", "cmd": "review.run", "cwd": cwd, "base": base,
        "branch": branch, "context": context, "agents": agents.join(","),
    });
    // The report comes line by line.
    start_stream(app, id, request, "\n");
    Ok(())
}

/// Asks a saved review a follow-up question on the daemon, as the CLI and the
/// phone do: it picks the session or a fresh agent, falls over to another
/// agent, and files the answer under the review for every client. Streams on
/// the same `review://…:{id}` events as a run; the answer comes in pieces.
#[tauri::command]
pub async fn review_ask(
    app: AppHandle,
    id: String,
    cwd: String,
    branch: Option<String>,
    run_id: Option<String>,
    agent: String,
    question: String,
) -> Result<(), String> {
    let request = json!({
        "id": "1", "cmd": "review.ask", "cwd": cwd, "base": branch,
        "run_id": run_id, "agent": agent, "question": question,
    });
    start_stream(app, id, request, "");
    Ok(())
}

/// Streams `request`'s events to the frontend until the daemon ends it, each
/// piece of text followed by `text_end`. Cancellable by `id`.
fn start_stream(app: AppHandle, id: String, request: serde_json::Value, text_end: &'static str) {
    // Cancelling aborts this and only this: reading from the daemon.
    let streaming = {
        let (app, id) = (app.clone(), id.clone());
        tokio::spawn(async move {
            if let Err(error) = stream_review(&app, &id, request, text_end).await {
                emit(&app, &id, "error", json!({ "message": error }));
            }
        })
    };
    if let Ok(mut runs) = running().lock() {
        runs.insert(id.clone(), streaming.abort_handle());
    }

    // `done` waits on that task from outside it, because it has to go out
    // however the run ended — cancelled included. It used to live inside the
    // task `review_cancel` aborts, so Stop never emitted it: the panel waited
    // for it forever, with a dead button and the worktree it had prepared
    // never released.
    tokio::spawn(async move {
        let _ = streaming.await;
        emit(&app, &id, "done", json!({}));
        if let Ok(mut runs) = running().lock() {
            runs.remove(&id);
        }
    });
}

async fn stream_review(app: &AppHandle, id: &str, request: serde_json::Value, text_end: &str) -> Result<(), String> {
    let stream = TcpStream::connect(daemon_addr()).await.map_err(|e| e.to_string())?;
    let (read_half, mut write_half) = stream.into_split();
    write_half.write_all(format!("{request}\n").as_bytes()).await.map_err(|e| e.to_string())?;

    let mut lines = BufReader::new(read_half).lines();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        // The envelope is taken apart by the shared crate, as in the CLI.
        let piece = match parse_ipc_line(&line) {
            IpcLine::End | IpcLine::Stream(StreamLine::Done) => break,
            IpcLine::Other => continue,
            IpcLine::Refused(reason) => return Err(reason),
            IpcLine::Stream(piece) => piece,
        };
        match piece {
            StreamLine::Batch { index, total, agent, label } => {
                emit(app, id, "batch", json!({ "index": index, "total": total, "agent": agent, "label": label }))
            }
            StreamLine::Synthesis => emit(app, id, "synthesis", json!({})),
            StreamLine::Session { agent, id: session } => {
                emit(app, id, "session", json!({ "agent": agent, "sessionId": session }))
            }
            StreamLine::Tool(tool) => emit(app, id, "tool", json!({ "tool": tool })),
            // The id the daemon files this run under.
            StreamLine::Run(run) => emit(app, id, "run", json!({ "runId": run })),
            StreamLine::Error(message) => emit(app, id, "error", json!({ "message": message })),
            // This panel builds the document itself, stage by stage, because
            // it checkpoints after each one — the engine's arrives at the end.
            // Passed on all the same, so it never lands in the report as text.
            StreamLine::Document(document) => emit(app, id, "document", json!({ "document": document })),
            StreamLine::Text(text) => emit(app, id, "chunk", json!({ "text": format!("{text}{text_end}") })),
            StreamLine::Done => break,
        }
    }
    Ok(())
}
