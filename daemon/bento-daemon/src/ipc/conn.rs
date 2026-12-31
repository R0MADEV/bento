//! One client's connection: its requests in, its replies and news out, and
//! everything it started stopped when it goes.

use super::{dispatch, Request, Subscriptions};
use crate::remote::RemoteControl;
use bento_core::PtyManager;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

pub async fn serve(listener: TcpListener, manager: PtyManager, remote: RemoteControl) -> std::io::Result<()> {
    loop {
        // A failed accept is one client's problem (it reset before being
        // taken, or the descriptors ran out for a moment): leaving here would
        // end the daemon and every terminal with it.
        let socket = match listener.accept().await {
            Ok((socket, _)) => {
                bento_core::wire::quick(&socket);
                socket
            }
            Err(error) => {
                eprintln!("bento-daemon: accept failed: {error}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            }
        };
        let manager = manager.clone();
        let remote = remote.clone();
        tokio::spawn(async move {
            let _ = handle_conn(socket, manager, remote).await;
        });
    }
}

pub(super) async fn handle_conn(socket: TcpStream, manager: PtyManager, remote: RemoteControl) -> std::io::Result<()> {
    let (read_half, mut write_half) = socket.into_split();

    let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
    // What is written stops counting as waiting (`BACKLOG_CAP`). Replies are
    // never counted, so the count is only taken down as far as zero.
    let subscribed_backlog: std::sync::Arc<std::sync::atomic::AtomicUsize> = Default::default();
    let backlog = subscribed_backlog.clone();
    let writer = tokio::spawn(async move {
        while let Some(line) = out_rx.recv().await {
            if write_half.write_all(&bento_core::wire::framed(&line)).await.is_err() {
                break;
            }
            let written = line.len();
            let _ = backlog.fetch_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |waiting| {
                Some(waiting.saturating_sub(written))
            });
        }
    });

    // The tasks that end with this connection: the news subscriptions, and
    // the background task actually running an agent subprocess for
    // review.run/review.ask on this connection (not the small forwarding
    // task) — aborted when the connection ends so a client disconnecting
    // (including the TUI's explicit cancel, which just drops its socket)
    // stops the real, possibly billed, agent process instead of leaving it
    // to finish unseen. Requires the spawned Command to be
    // `.kill_on_drop(true)` (see review/mod.rs, review/ask.rs) — aborting a
    // tokio task alone does not kill a child process by default.
    let mut review_tasks: Vec<tokio::task::JoinHandle<()>> = Vec::new();

    // One output forwarder per terminal on this connection. The desktop
    // subscribes again for every panel that shows an already-open terminal, and
    // a second forwarder would repeat every chunk to the same client.
    let mut subscribed = Subscriptions::new();
    subscribed.backlog = subscribed_backlog;

    let mut lines = BufReader::new(read_half).lines();
    // A read error (a client killed mid-write, a reset) ends the connection
    // like a clean close does: what it started must still be stopped.
    while let Ok(Some(line)) = lines.next_line().await {
        // A long-lived connection (the desktop's) would keep every finished one.
        review_tasks.retain(|task| !task.is_finished());
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(&line) {
            // Off this loop, so what comes after it —typing in a terminal,
            // say— does not wait for git or gh to answer.
            Ok(request) if runs_tools(&request.cmd) => {
                let (manager, remote, out) = (manager.clone(), remote.clone(), out.clone());
                tokio::task::spawn_blocking(move || {
                    let (mut no_tasks, mut no_subscriptions) = (Vec::new(), Subscriptions::new());
                    dispatch(request, &manager, &remote, &out, &mut no_tasks, &mut no_subscriptions);
                });
            }
            Ok(request) => dispatch(request, &manager, &remote, &out, &mut review_tasks, &mut subscribed),
            Err(error) => {
                let _ = out.send(json!({"ok": false, "error": format!("bad request: {error}")}).to_string());
            }
        }
    }

    for task in review_tasks {
        task.abort();
    }
    // The terminals it sized go back to the clients still showing them.
    manager.leave_size(subscribed.client);
    // Each forwarder holds a sender too: while one lived, the writer below
    // never ended and the socket stayed open.
    drop(subscribed);
    drop(out);
    let _ = writer.await;
    Ok(())
}

/// Commands that run git, gh or docker, which can take seconds or wait on the
/// network. The streamed reviews already run apart, ending with the connection.
pub(super) fn runs_tools(cmd: &str) -> bool {
    let is_streamed = cmd == "review.run" || cmd == "review.ask" || super::review_runs::streams(cmd);
    let is_tool_family = cmd.starts_with("tasks.") || cmd.starts_with("review.") || cmd.starts_with("docker.");
    let runs_git = is_tool_family || cmd == "projects.list";
    runs_git && !is_streamed
}
