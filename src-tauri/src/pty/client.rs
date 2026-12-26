//! The daemon client: connecting, forwarding its output to the frontend, and
//! starting or replacing the daemon process when needed. There are no Tauri
//! commands here, only the conversation with the daemon.

// Terminals live in the bento-daemon (out-of-process) so they survive the app
// closing and can be shared with the CLI and the phone. This module is a thin
// client: it forwards the pty_* commands to the daemon over a single localhost
// connection and re-emits the daemon's output as the `pty-output-<id>` /
// `pty-exit-<id>` events the frontend already listens on.
//!
// `terminal.open` is request/response so `pty_spawn` learns whether it reattached
// to an existing terminal — the caller must then not replay a launch command.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use super::output_batch::{OutputBatch, BATCH_CAP};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

pub struct PtyManager {
    addr: String,
    tx: Arc<Mutex<Option<mpsc::UnboundedSender<String>>>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>,
    counter: AtomicU64,
    /// Stored so `ensure_connected` can reconnect without needing an AppHandle parameter.
    app: Arc<Mutex<Option<AppHandle>>>,
    /// Serializes connect attempts: the app-startup connect and any command
    /// racing in via `ensure_connected` must not both kill+respawn the daemon
    /// concurrently, or whichever's server lands on the loser's daemon dies
    /// with it (this is why the remote/phone server used to silently die at
    /// startup even though it briefly logged as started).
    connect_lock: tokio::sync::Mutex<()>,
    /// The terminals on screen, subscribed again on every new connection.
    pub(super) subscribed: super::subscribed::Subscribed,
    /// Which connection is the current one: a reader that ends late must not
    /// clear the newer connection's sender.
    generation: Arc<AtomicU64>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self {
            addr: bento_core::daemon_process::addr(),
            tx: Arc::new(Mutex::new(None)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            counter: AtomicU64::new(0),
            app: Arc::new(Mutex::new(None)),
            connect_lock: tokio::sync::Mutex::new(()),
            subscribed: Default::default(),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl PtyManager {
    /// Connect to the daemon and start forwarding its output to the frontend.
    /// Reuses the daemon already running — whoever started it, CLI or app — so
    /// its terminals and phone server carry on; it is replaced only when its
    /// binary was rebuilt since it started. Safe to call again after a
    /// disconnect — replaces the old connection.
    pub async fn connect(&self, app: AppHandle) -> Result<(), String> {
        let _guard = self.connect_lock.lock().await;
        self.connect_locked(app).await
    }

    async fn connect_locked(&self, app: AppHandle) -> Result<(), String> {
        *self.app.lock().unwrap() = Some(app.clone());

        self.start_daemon_unless_current().await;
        let stream = TcpStream::connect(&self.addr)
            .await
            .map_err(|e| e.to_string())?;
        let (read_half, mut write_half) = stream.into_split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *self.tx.lock().unwrap() = Some(tx);
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current = self.generation.clone();

        tauri::async_runtime::spawn(async move {
            while let Some(line) = rx.recv().await {
                if write_half.write_all(line.as_bytes()).await.is_err()
                    || write_half.write_all(b"\n").await.is_err()
                {
                    break;
                }
            }
        });

        let pending = self.pending.clone();
        let tx_slot = self.tx.clone();
        let app_for_resubscribe = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut reader = BufReader::with_capacity(BATCH_CAP, read_half);
            let mut batch = OutputBatch::default();
            let mut line = String::new();
            loop {
                // Whatever is already in the socket buffer joins the batch; it
                // goes out once the buffer runs dry, so no latency is added.
                let nothing_waiting = reader.buffer().is_empty();
                if batch.is_full() || nothing_waiting {
                    flush_output(&app, &mut batch);
                }
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(event) = value.get("event").and_then(Value::as_str) {
                    if event != "terminal.output" {
                        // Output that came first must paint first (an exit closes the panel).
                        flush_output(&app, &mut batch);
                    }
                    match event {
                        "terminal.output" => {
                            if let (Some(id), Some(data)) = (
                                value.get("pty_id").and_then(Value::as_str),
                                value.get("data").and_then(Value::as_str),
                            ) {
                                batch.push(id, data);
                            }
                        }
                        "terminal.title" => {
                            if let (Some(id), Some(title)) = (
                                value.get("pty_id").and_then(Value::as_str),
                                value.get("title").and_then(Value::as_str),
                            ) {
                                let _ = app.emit(&format!("pty-title-{id}"), title.to_string());
                            }
                        }
                        "terminal.size" => {
                            if let (Some(id), Some(rows), Some(cols)) = (
                                value.get("pty_id").and_then(Value::as_str),
                                value.get("rows").and_then(Value::as_u64),
                                value.get("cols").and_then(Value::as_u64),
                            ) {
                                let _ = app.emit(&format!("pty-size-{id}"), json!({ "rows": rows, "cols": cols }));
                            }
                        }
                        // Something the clients share changed (`bento_core::shared`).
                        "shared.changed" => {
                            if let Some(what) = value.get("what").and_then(Value::as_str) {
                                let _ = app.emit("shared-changed", what.to_string());
                            }
                        }
                        // A terminal started or stopped working, waiting or calling
                        // (`bento_core::activity`).
                        "terminal.activity" => {
                            let _ = app.emit("terminal-activity", value.clone());
                        }
                        // A pull request's CI just passed or failed (`bento_review::ci_turn`).
                        "ci.turned" => {
                            let _ = app.emit("ci-turned", value.clone());
                        }
                        "terminal.exit" => {
                            if let Some(id) = value.get("pty_id").and_then(Value::as_str) {
                                let _ = app.emit(&format!("pty-exit-{id}"), ());
                            }
                        }
                        _ => {}
                    }
                } else if let Some(id) = value.get("id").and_then(Value::as_str) {
                    if let Some(sender) = pending.lock().unwrap().remove(id) {
                        let _ = sender.send(value);
                    }
                }
            }
            flush_output(&app, &mut batch);
            // Daemon disconnected. Only this connection's sender is cleared:
            // a newer one may already be in place.
            let is_current = current.load(Ordering::SeqCst) == generation;
            if !is_current {
                return;
            }
            *tx_slot.lock().unwrap() = None;
            // Reconnected now rather than on the next request: until then what
            // is typed goes nowhere and the terminals on screen stay silent.
            tokio::time::sleep(Duration::from_millis(300)).await;
            reconnect(&app);
        });
        // Each connection asks to be told about shared changes, CI turns and
        // terminal activity:
        // a reconnect to a restarted daemon subscribes again.
        let _ = self.send(json!({ "cmd": "shared.subscribe" }).to_string());
        let _ = self.send(json!({ "cmd": "ci.subscribe" }).to_string());
        let _ = self.send(json!({ "cmd": "activity.subscribe" }).to_string());
        // The terminals on screen again. Each is cleared first: subscribing
        // replays what it shows, which would otherwise be painted twice.
        for id in self.subscribed.ids() {
            let _ = app_for_resubscribe.emit(&format!("pty-reset-{id}"), ());
            let _ = self.send(super::subscribed::subscribe_line(&id));
        }
        Ok(())
    }

    /// Leave a current daemon alone; stop an outdated one; start one when none
    /// is answering.
    async fn start_daemon_unless_current(&self) {
        // Reused, replaced or started by the rule every client follows.
        let binary = bento_core::daemon_process::binary();
        bento_core::daemon_process::ensure_running(&self.addr, binary.as_deref(), spawn_daemon).await;
    }

    /// Reconnect to the daemon if the connection is gone. No-op when already connected.
    /// Guarded by the same lock as `connect` so a command racing in while the
    /// app-startup connect is still in flight waits for it instead of also
    /// kill+respawning the daemon (see `connect_lock` doc comment).
    pub(super) async fn ensure_connected(&self) -> Result<(), String> {
        let _guard = self.connect_lock.lock().await;
        if self.tx.lock().unwrap().is_none() {
            let app = self
                .app
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| "bento-daemon not initialized".to_string())?;
            self.connect_locked(app).await?;
        }
        Ok(())
    }

    /// Fire a command with no reply (write/resize/close/subscribe).
    pub(super) fn send(&self, line: String) -> Result<(), String> {
        let result = self
            .tx
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("bento-daemon not connected (is it running?)")?
            .send(line);
        if result.is_err() {
            *self.tx.lock().unwrap() = None;
        }
        result.map_err(|_| "bento-daemon disconnected".to_string())
    }

    /// Send a command and await its reply. Auto-reconnects if the daemon died.
    pub(super) async fn request(&self, command: Value) -> Result<Value, String> {
        self.request_within(command, Duration::from_secs(5)).await
    }

    /// The same, for a command that takes longer than a reply does: deleting
    /// a task stops its Docker stack first.
    pub(crate) async fn request_within(&self, mut command: Value, wait: Duration) -> Result<Value, String> {
        self.ensure_connected().await?;
        let id = format!("r{}", self.counter.fetch_add(1, Ordering::SeqCst));
        command["id"] = json!(id);
        let (send, recv) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), send);
        if let Err(error) = self.send(command.to_string()) {
            self.pending.lock().unwrap().remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(wait, recv).await {
            Ok(Ok(value)) => {
                if value.get("ok").and_then(Value::as_bool) == Some(true) {
                    Ok(value.get("data").cloned().unwrap_or(Value::Null))
                } else {
                    Err(value
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("daemon error")
                        .to_string())
                }
            }
            _ => {
                self.pending.lock().unwrap().remove(&id);
                Err("bento-daemon did not respond".into())
            }
        }
    }
}

fn flush_output(app: &AppHandle, batch: &mut OutputBatch) {
    for (id, data) in batch.take() {
        let _ = app.emit(&format!("pty-output-{id}"), data);
    }
}

/// Connects again in the background. Boxed: the connection it makes starts
/// a reader that may call this again, and a future cannot contain itself.
fn reconnect(app: &AppHandle) {
    let manager = app.state::<Arc<PtyManager>>().inner().clone();
    let again: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
        let _ = manager.ensure_connected().await;
    });
    tauri::async_runtime::spawn(again);
}

/// Launch the daemon detached, so it keeps serving the CLI and the phone after
/// the app quits.
fn spawn_daemon() {
    let Some(binary) = bento_core::daemon_process::binary() else {
        eprintln!("bento: bento-daemon binary not found");
        return;
    };
    match bento_core::daemon_process::spawn_detached(std::process::Command::new(binary)) {
        // Reap it if it exits while the app is still open, so it does not
        // linger as a zombie; once the app quits, launchd/init adopts it.
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("bento: could not start bento-daemon ({error})"),
    }
}
