//! Shared plumbing for the `review.run`/`review.ask` IPC streaming
//! protocol: connect, send the request, read the ack, then classify and
//! forward chunks until `review.done`. Used by both the one-shot CLI
//! (`bento review run`/`ask`, which prints the events synchronously) and
//! the TUI panel's Review tab (which feeds a redraw loop) — extracted so
//! the connection/ack/classification logic has exactly one implementation.

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use bento_review::stream::{parse_ipc_line, IpcLine, StreamLine};
use tokio::sync::mpsc;

pub(crate) enum ReviewEvent {
    Content(String),
    /// A marker of the stream (a stage, the run, its session, a tool, an
    /// error), as the shared crate reads it: never re-encoded here.
    Marker(StreamLine),
    /// The finished review, assembled by the engine. It replaces whatever the
    /// chunks had built up: one review reads the same wherever it was run.
    Document(String),
    Done,
}

/// Returns the event receiver plus the background task's `JoinHandle` so a
/// caller that wants to support cancelling an in-flight review (the TUI's
/// Review tab) can `.abort()` it — the one-shot CLI just drops its handle
/// and lets the task run to completion.
pub(crate) fn spawn_review_stream(body: Value) -> (mpsc::UnboundedReceiver<ReviewEvent>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
        run(body, tx).await;
    });
    (rx, handle)
}

/// `review.start` or `review.relaunch`, then following the review the daemon
/// answers with, on one connection. Ending the task only stops following:
/// the review is the daemon's.
pub(crate) fn spawn_started_review(body: Value) -> (mpsc::UnboundedReceiver<ReviewEvent>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
        started(body, tx).await;
    });
    (rx, handle)
}

fn fail(tx: &mpsc::UnboundedSender<ReviewEvent>, reason: String) {
    let _ = tx.send(ReviewEvent::Marker(StreamLine::Error(reason)));
    let _ = tx.send(ReviewEvent::Done);
}

async fn started(body: Value, tx: mpsc::UnboundedSender<ReviewEvent>) {
    let Ok(stream) = bento_core::wire::connect(crate::addr()).await else {
        return fail(&tx, crate::i18n::t("no se pudo conectar al daemon").into());
    };
    let (read, mut write) = stream.into_split();
    if write.write_all(&bento_core::wire::framed(&body.to_string())).await.is_err() {
        let _ = tx.send(ReviewEvent::Done);
        return;
    }
    let mut lines = BufReader::new(read).lines();
    let answer = lines.next_line().await.ok().flatten().and_then(|line| serde_json::from_str::<Value>(&line).ok()).unwrap_or(Value::Null);
    let Some(id) = answer.pointer("/data/run_id").and_then(Value::as_str) else {
        let reason = answer.get("error").and_then(Value::as_str).unwrap_or("daemon error");
        return fail(&tx, reason.to_string());
    };
    let follow = serde_json::json!({ "id": "1", "cmd": "review.follow", "run_id": id });
    if write.write_all(&bento_core::wire::framed(&follow.to_string())).await.is_err() {
        let _ = tx.send(ReviewEvent::Done);
        return;
    }
    pump(lines, tx).await;
}

async fn run(body: Value, tx: mpsc::UnboundedSender<ReviewEvent>) {
    let Ok(mut stream) = bento_core::wire::connect(crate::addr()).await else {
        return fail(&tx, crate::i18n::t("no se pudo conectar al daemon").into());
    };
    if stream.write_all(&bento_core::wire::framed(&body.to_string())).await.is_err() {
        let _ = tx.send(ReviewEvent::Done);
        return;
    }
    pump(BufReader::new(stream).lines(), tx).await;
}

/// Classifies and forwards the stream's lines until it ends.
async fn pump<R: tokio::io::AsyncBufRead + Unpin>(mut lines: tokio::io::Lines<R>, tx: mpsc::UnboundedSender<ReviewEvent>) {
    while let Ok(Some(line)) = lines.next_line().await {
        // Taken apart by the shared crate, so the CLI, the phone client and
        // the desktop app cannot drift on the wire format.
        let event = match parse_ipc_line(&line) {
            IpcLine::End => break,
            IpcLine::Refused(reason) => {
                let _ = tx.send(ReviewEvent::Marker(StreamLine::Error(reason)));
                break;
            }
            IpcLine::Other | IpcLine::Stream(StreamLine::Done) => continue,
            IpcLine::Stream(StreamLine::Text(text)) => ReviewEvent::Content(text),
            IpcLine::Stream(StreamLine::Document(document)) => ReviewEvent::Document(document),
            IpcLine::Stream(marker) => ReviewEvent::Marker(marker),
        };
        let _ = tx.send(event);
    }
    let _ = tx.send(ReviewEvent::Done);
}


