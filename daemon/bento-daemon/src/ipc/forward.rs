//! A terminal's output forwarded to one subscribed client.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bento_core::{FlowClient, PtyEvent, PtyManager};
use serde_json::json;
use tokio::sync::{broadcast, mpsc};

use super::BACKLOG_CAP;

/// Sends `pty_id`'s events to the client until it goes away or the terminal ends.
pub(super) fn forward(
    mut rx: broadcast::Receiver<PtyEvent>,
    out: mpsc::UnboundedSender<String>,
    pty_id: String,
    flow: Option<Arc<FlowClient>>,
    backlog: Arc<AtomicUsize>,
    catching_up: PtyManager,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // The event that ended the last merge, handled next.
        let mut held = None;
        loop {
            let event = match held.take() {
                Some(event) => event,
                None => rx.recv().await,
            };
            match event {
                Ok(PtyEvent::Output(text)) => {
                    let (text, next) = bento_core::gather::gather(text, &mut rx);
                    held = next;
                    // The client is not reading: wait for room. Meanwhile
                    // the terminal runs ahead, and past its own buffer this
                    // forwarder lags and catches the client up, as on any lag.
                    room(&backlog).await;
                    if let Some(flow) = &flow { flow.sent(text.encode_utf16().count()) }
                    // The connection is gone: stop, so its flow seat
                    // is released instead of pausing the terminal.
                    let line = json!({ "event": "terminal.output", "pty_id": pty_id, "data": text }).to_string();
                    backlog.fetch_add(line.len(), Ordering::SeqCst);
                    if out.send(line).is_err() { break }
                }
                // Renaming from one client has to show up in
                // the others: HTTP already sent it and here it was
                // dropped, so the desktop never found out.
                Ok(PtyEvent::TitleChanged(title)) => {
                    let _ = out.send(
                        json!({ "event": "terminal.title", "pty_id": pty_id, "title": title }).to_string(),
                    );
                }
                Ok(PtyEvent::Resized { rows, cols }) => {
                    let _ = out.send(
                        json!({ "event": "terminal.size", "pty_id": pty_id, "rows": rows, "cols": cols }).to_string(),
                    );
                }
                Ok(PtyEvent::Exit(code)) => {
                    let _ = out.send(
                        json!({ "event": "terminal.exit", "pty_id": pty_id, "code": code }).to_string(),
                    );
                    break;
                }
                // Output went by without this client: it is sent a
                // reset and the terminal as it is now, instead of
                // being cut off and never updated again.
                // Only once there is room, and once for all it missed: built
                // as soon as it lagged, a fast program lapped it again while
                // the catch-up was made, and catch-ups piled up unbounded.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    room(&backlog).await;
                    held = None;
                    rx = rx.resubscribe();
                    let Some(text) = catching_up.catch_up(&pty_id) else { break };
                    if let Some(flow) = &flow { flow.sent(text.encode_utf16().count()) }
                    let line = json!({ "event": "terminal.output", "pty_id": pty_id, "data": text }).to_string();
                    backlog.fetch_add(line.len(), Ordering::SeqCst);
                    if out.send(line).is_err() { break }
                }
                Err(_) => break,
            }
        }
    })
}

/// Waits until what waits for the client is back under its cap.
async fn room(backlog: &AtomicUsize) {
    while backlog.load(Ordering::SeqCst) > BACKLOG_CAP {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::OpenOptions;
    use std::time::Duration;

    /// A program writing many short lines laps a client that doesn't read
    /// while its catch-up is being built, again and again: each catch-up was
    /// queued without waiting for room, and the daemon grew by hundreds of
    /// megabytes for one slow client.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_client_that_does_not_read_never_has_more_than_its_cap_waiting() {
        let manager = PtyManager::new();
        let opts = OpenOptions {
            id: Some("pty-lapping".into()),
            command: Some(vec!["/bin/sh".into(), "-c".into(), "i=0; while [ $i -lt 300000 ]; do echo line$i; i=$((i+1)); done; sleep 30".into()]),
            ..OpenOptions::default()
        };
        manager.open(opts).unwrap();
        let rx = manager.subscribe("pty-lapping").unwrap();
        let (out, mut queued) = mpsc::unbounded_channel::<String>();
        let backlog = Arc::new(AtomicUsize::new(0));
        let forwarder = forward(rx, out, "pty-lapping".into(), None, backlog.clone(), manager.clone());

        // A client that reads, but slowly: a line every 2ms, taken off what
        // waits as the socket writer does.
        let mut waiting = 0usize;
        let mut peak = 0usize;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(2)).await;
            while let Ok(line) = queued.try_recv() {
                waiting += line.len();
            }
            peak = peak.max(waiting);
            let taken = waiting.min(200);
            waiting -= taken;
            let _ = backlog.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |now| Some(now.saturating_sub(taken)));
        }
        forwarder.abort();
        let _ = manager.close("pty-lapping");
        let one_catch_up = 2 * 1024 * 1024;
        assert!(peak <= BACKLOG_CAP + one_catch_up, "{peak} bytes waited for a client that reads slowly");
    }
}
