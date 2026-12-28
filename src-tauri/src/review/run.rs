//! Following a review, and asking one, from the desktop app.
//!
//! The review belongs to the daemon (`review_runs` there): launching it is
//! `runs::review_start`, and this follows one already running, or finished,
//! from its first line. Leaving it — another review picked, the panel closed —
//! only stops the following; stopping the review is `runs::review_cancel`.
//! The stream is parsed with the same code as the CLI (`bento_review::stream`).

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

/// The streams being followed, by id, each with the turn it was opened in.
/// Following an id again replaces the stream before it; the turn keeps the
/// one before, on its way out, from taking the new one off the map.
#[derive(Default)]
struct Followed {
    turn: u64,
    streams: HashMap<String, (u64, tokio::task::AbortHandle)>,
}

impl Followed {
    /// Takes `id`'s place for `handle`, giving back the stream it replaces.
    fn take(&mut self, id: &str, handle: tokio::task::AbortHandle) -> (u64, Option<tokio::task::AbortHandle>) {
        self.turn += 1;
        let before = self.streams.insert(id.to_string(), (self.turn, handle));
        (self.turn, before.map(|(_, handle)| handle))
    }

    /// Gives `id` up, if it is still the stream of `turn`.
    fn leave(&mut self, id: &str, turn: u64) {
        let is_ours = self.streams.get(id).is_some_and(|(held, _)| *held == turn);
        if is_ours {
            self.streams.remove(id);
        }
    }

    fn drop_stream(&mut self, id: &str) -> Option<tokio::task::AbortHandle> {
        self.streams.remove(id).map(|(_, handle)| handle)
    }
}

/// The connection of everything followed. Holds the `AbortHandle` rather than
/// the task: the task is awaited by whoever emits `done`, so leaving cuts the
/// connection without taking that last event down with it.
fn followed() -> &'static Mutex<Followed> {
    static FOLLOWED: OnceLock<Mutex<Followed>> = OnceLock::new();
    FOLLOWED.get_or_init(Default::default)
}

fn emit(app: &AppHandle, id: &str, kind: &str, payload: serde_json::Value) {
    let _ = app.emit(&format!("review://{kind}:{id}"), payload);
}

/// Stops following `id`: the review, if it runs, carries on in the daemon.
/// Unknown ids are not an error: what already ended is not followed.
#[tauri::command]
pub fn review_unfollow(id: String) {
    let handle = followed().lock().ok().and_then(|mut followed| followed.drop_stream(&id));
    if let Some(handle) = handle {
        handle.abort();
    }
}

/// Follows review `id` from its first line, on `review://…:{id}`; a finished
/// one is replayed and ends at once.
#[tauri::command]
pub async fn review_follow(app: AppHandle, id: String) -> Result<(), String> {
    let request = json!({ "id": "1", "cmd": "review.follow", "run_id": id });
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
/// piece of text followed by `text_end`. Left by `id`.
fn start_stream(app: AppHandle, id: String, request: serde_json::Value, text_end: &'static str) {
    // Leaving aborts this and only this: reading from the daemon.
    let streaming = {
        let (app, id) = (app.clone(), id.clone());
        tokio::spawn(async move {
            if let Err(error) = stream_review(&app, &id, request, text_end).await {
                emit(&app, &id, "error", json!({ "message": error }));
            }
        })
    };
    let taken = followed().lock().ok().map(|mut followed| followed.take(&id, streaming.abort_handle()));
    let Some((turn, before)) = taken else { return };
    // The same review followed twice would say every line twice.
    if let Some(before) = before {
        before.abort();
    }

    // `done` waits on that task from outside it, because it has to go out
    // however the stream ended — left included. It used to live inside the
    // task that is aborted, so leaving never emitted it and the panel waited
    // for it forever.
    tokio::spawn(async move {
        let _ = streaming.await;
        emit(&app, &id, "done", json!({}));
        if let Ok(mut followed) = followed().lock() {
            followed.leave(&id, turn);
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

#[cfg(test)]
mod tests {
    use super::Followed;

    fn handle() -> tokio::task::AbortHandle {
        tokio::spawn(std::future::pending::<()>()).abort_handle()
    }

    #[tokio::test]
    async fn following_a_review_again_replaces_the_stream_before() {
        let mut followed = Followed::default();
        let (first, none) = followed.take("7", handle());
        assert!(none.is_none());
        let (second, before) = followed.take("7", handle());
        assert!(before.is_some(), "the stream before is handed back, to be stopped");

        followed.leave("7", first);
        assert!(followed.streams.contains_key("7"), "the old stream leaving does not take the new one");
        followed.leave("7", second);
        assert!(followed.streams.is_empty());
    }

    #[tokio::test]
    async fn leaving_one_leaves_only_that_one() {
        let mut followed = Followed::default();
        followed.take("1", handle());
        followed.take("2", handle());
        assert!(followed.drop_stream("1").is_some());
        assert!(followed.drop_stream("1").is_none(), "already left");
        assert!(followed.streams.contains_key("2"));
    }
}
