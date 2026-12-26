pub(crate) mod activity;
mod conn;
pub use conn::serve;
mod docker;
mod review;
pub(crate) mod shared;
mod tasks;
mod task_log;
pub(crate) mod task_overview;

use crate::remote::RemoteControl;
use bento_core::{OpenOptions, PtyEvent, PtyManager};
use serde::Deserialize;
use std::sync::Arc;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

#[derive(Deserialize)]
pub(crate) struct Request {
    #[serde(default)]
    pub(crate) id: Option<String>,
    pub(crate) cmd: String,
    #[serde(default)]
    pub(crate) pty_id: Option<String>,
    #[serde(default)]
    pub(crate) cwd: Option<String>,
    #[serde(default)]
    pub(crate) shell: Option<String>,
    /// `daemon.upgrade`: the daemon binary to become.
    #[serde(default)]
    pub(crate) binary: Option<String>,
    /// What a new terminal belongs to (`bento_core::task_scope`), if anything.
    #[serde(default)]
    pub(crate) scope: Option<String>,
    #[serde(default)]
    pub(crate) command: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) env: Option<std::collections::HashMap<String, String>>,
    #[serde(default)]
    pub(crate) data: Option<String>,
    #[serde(default)]
    pub(crate) paths: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) force: Option<bool>,
    #[serde(default)]
    pub(crate) flow: Option<bool>,
    /// `terminal.ack`: output painted, in UTF-16 units.
    #[serde(default)]
    pub(crate) chars: Option<u64>,
    #[serde(default)]
    pub(crate) rows: Option<u16>,
    #[serde(default)]
    pub(crate) cols: Option<u16>,
    #[serde(default)]
    pub(crate) port: Option<u16>,
    #[serde(default)]
    pub(crate) token: Option<String>,
    #[serde(default)]
    pub(crate) use_tailscale: Option<bool>,
    #[serde(default)]
    pub(crate) title: Option<String>,
    #[serde(default)]
    pub(crate) base: Option<String>,
    #[serde(default)]
    pub(crate) pr: Option<u64>,
    #[serde(default)]
    pub(crate) comment_id: Option<u64>,
    #[serde(default)]
    pub(crate) event: Option<String>,
    #[serde(default)]
    pub(crate) question: Option<String>,
    #[serde(default)]
    pub(crate) agent: Option<String>,
    #[serde(default)]
    pub(crate) branch: Option<String>,
    #[serde(default)]
    pub(crate) context: Option<String>,
    #[serde(default)]
    pub(crate) agents: Option<String>,
    #[serde(default)]
    pub(crate) content: Option<String>,
    /// Which review run a checkpoint belongs to, so its incremental saves land
    /// on one entry and two runs of the same branch keep both.
    #[serde(default)]
    pub(crate) run_id: Option<String>,
    #[serde(default)]
    pub(crate) session_id: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) recipes_dir: Option<String>,
    #[serde(default)]
    pub(crate) limit: Option<u32>,
    /// The line of the new file being commented on, for
    /// `review.pr_inline_comment`.
    #[serde(default)]
    pub(crate) line: Option<u64>,
    /// The first line of a multi-line comment, like the one left by
    /// dragging on GitHub. `bento_review` already knew how to anchor it; the socket
    /// didn't let it through, so only a single line could be commented on.
    #[serde(default)]
    pub(crate) start_line: Option<u64>,
    /// Whether a thread gets resolved or reopened, for `review.pr_thread_resolve`.
    #[serde(default)]
    pub(crate) resolved: Option<bool>,
}

pub async fn bind(addr: &str) -> std::io::Result<TcpListener> {
    let listener = TcpListener::bind(addr).await?;
    eprintln!("bento-daemon listening on {addr}");
    Ok(listener)
}

pub(crate) fn ok(id: &Option<String>, data: Value) -> String {
    json!({ "id": id, "ok": true, "data": data }).to_string()
}

pub(crate) fn fail(id: &Option<String>, message: String) -> String {
    json!({ "id": id, "ok": false, "error": message }).to_string()
}

/// Spawns a task that forwards a review stream (`ask()`/`run_review()`) to
/// the client as `review.output` events, finishing with `review.done`.
/// `[DONE]` is those functions' own end-of-stream sentinel — swallowed here
/// since the client already gets an explicit `review.done` event right after.
pub(crate) fn spawn_review_stream(out: mpsc::UnboundedSender<String>) -> tokio::sync::mpsc::Sender<String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
    tokio::spawn(async move {
        while let Some(chunk) = rx.recv().await {
            if chunk == "[DONE]" { continue; }
            let _ = out.send(json!({ "event": "review.output", "data": chunk }).to_string());
        }
        let _ = out.send(json!({ "event": "review.done" }).to_string());
    });
    tx
}

/// A terminal this connection forwards: its flow seat when it asked for flow
/// control, and the task forwarding the output. Dropping it (unsubscribe, a
/// new terminal on the same id, the connection closing) stops that task, which
/// releases the seat so the terminal no longer waits on this connection.
pub(crate) struct Subscription {
    flow: Option<Arc<bento_core::FlowClient>>,
    forwarder: tokio::task::AbortHandle,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}

/// Bytes of output that may wait for one connection: past it, its terminals
/// fall behind (their forwarders end, as on any lag) instead of the daemon's
/// memory growing for a client that stopped reading.
pub(crate) const BACKLOG_CAP: usize = 4 * 1024 * 1024;

/// Terminals this connection forwards, by id, and the bytes of their output
/// waiting to be written to it (`BACKLOG_CAP`).
pub(crate) struct Subscriptions {
    by_id: std::collections::HashMap<String, Subscription>,
    pub(crate) backlog: Arc<std::sync::atomic::AtomicUsize>,
}

impl Subscriptions {
    pub(crate) fn new() -> Self {
        Self { by_id: std::collections::HashMap::new(), backlog: Arc::default() }
    }
}

impl std::ops::Deref for Subscriptions {
    type Target = std::collections::HashMap<String, Subscription>;
    fn deref(&self) -> &Self::Target {
        &self.by_id
    }
}

impl std::ops::DerefMut for Subscriptions {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.by_id
    }
}

fn dispatch(req: Request, manager: &PtyManager, remote: &RemoteControl, out: &mpsc::UnboundedSender<String>, review_tasks: &mut Vec<tokio::task::JoinHandle<()>>, subscribed: &mut Subscriptions) {
    let send = |line: String| { let _ = out.send(line); };
    match req.cmd.as_str() {
        "daemon.status" => send(ok(&req.id, json!({
            "terminals": manager.list().len(),
            "stale": bento_core::daemon_process::running_binary_replaced(*crate::STARTED_AT),
            "protocol": bento_core::daemon_process::PROTOCOL,
            "pid": std::process::id(),
            // It can become a new build keeping its terminals (`daemon.upgrade`).
            "handoff": cfg!(unix),
        }))),

        "terminals.list" => {
            let list: Vec<Value> = manager.list().iter().map(|info| crate::agents::describe(info, manager)).collect();
            send(ok(&req.id, json!(list)));
        }

        // Notes are the user's files: they're read and written over this
        // socket, which is local. Not over HTTP — see docs/remote-exposure.md.
        "notes.list" => match bento_notes::list() {
            Ok(notes) => send(ok(&req.id, json!(notes))),
            Err(e) => send(fail(&req.id, e)),
        },

        "notes.read" => match &req.path {
            Some(name) => match bento_notes::read(name) {
                Ok(content) => send(ok(&req.id, json!(content))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "path (note name) required".into())),
        },

        "notes.write" => match (&req.path, &req.data) {
            (Some(name), Some(content)) => match bento_notes::write(name, content) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "path (note name) and data (content) required".into())),
        },

        "notes.delete" => match &req.path {
            Some(name) => match bento_notes::delete(name) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "path (note name) required".into())),
        },

        "projects.list" => send(ok(&req.id, json!(crate::remote::inventory::list_projects(manager)))),

        "terminal.open" => {
            let opts = OpenOptions {
                id: req.pty_id.clone(),
                title: req.title.clone(),
                shell: req.shell.clone(),
                command: req.command.clone(),
                cwd: req.cwd.clone(),
                env: req.env.clone().map(|m| m.into_iter().collect()).unwrap_or_default(),
                rows: req.rows.unwrap_or(0),
                cols: req.cols.unwrap_or(0),
                scope: req.scope.clone(),
            };
            match manager.open(opts) {
                Ok((id, reattached)) => {
                    // A brand-new terminal reusing a dead one's id needs a new
                    // forwarder, so the old subscription must not block it.
                    if !reattached { subscribed.remove(&id); }
                    send(ok(&req.id, json!({ "pty_id": id, "reattached": reattached })))
                }
                Err(error) => send(fail(&req.id, error)),
            }
        }

        "terminal.set_title" => match (&req.pty_id, &req.title) {
            (Some(id), Some(title)) => { manager.set_title(id, title); send(ok(&req.id, Value::Null)) }
            _ => send(fail(&req.id, "pty_id and title required".into())),
        },

        // A client shows it to the user: it no longer calls for them.
        "terminal.seen" => {
            if let Some(id) = &req.pty_id {
                manager.seen(id);
            }
            send(ok(&req.id, Value::Null));
        }
        "terminal.write" => match (&req.pty_id, &req.data) {
            (Some(id), Some(data)) => match manager.write(id, data) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(error) => send(fail(&req.id, error)),
            },
            _ => send(fail(&req.id, "pty_id and data required".into())),
        },

        "terminal.ack" => {
            let flow = req.pty_id.as_ref().and_then(|id| subscribed.get(id)).and_then(|sub| sub.flow.as_ref());
            if let (Some(flow), Some(chars)) = (flow, req.chars) {
                flow.ack(chars as usize);
            }
        }

        "terminal.resize" => match &req.pty_id {
            Some(id) => match manager.resize(id, req.rows.unwrap_or(24), req.cols.unwrap_or(80)) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(error) => send(fail(&req.id, error)),
            },
            None => send(fail(&req.id, "pty_id required".into())),
        },

        // Which agent the terminal runs, on which session and branch, so the
        // app can resume it after a restart: the last one the daemon saw there
        // (null if it never ran one). Read from the daemon's record, which it
        // keeps by probing every terminal every few seconds (`agents::watch`).
        "terminal.agent" => match &req.pty_id {
            Some(id) => {
                let agent = crate::agents::of(id).map(|record| crate::agents::as_running(&record));
                send(ok(&req.id, json!(agent)));
            }
            None => send(fail(&req.id, "pty_id required".into())),
        },

        "terminal.close" => match &req.pty_id {
            Some(id) => match manager.close(id) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(error) => send(fail(&req.id, error)),
            },
            None => send(fail(&req.id, "pty_id required".into())),
        },

        // A panel closed without killing its terminal: stop forwarding it here.
        "terminal.unsubscribe" => match &req.pty_id {
            Some(id) => {
                subscribed.remove(id);
                send(ok(&req.id, Value::Null));
            }
            None => send(fail(&req.id, "pty_id required".into())),
        },

        "terminal.subscribe" => match &req.pty_id {
            // Already forwarding this terminal to this client: a second
            // forwarder would send every chunk twice, and replaying the
            // scrollback would repaint it on the panels already showing it.
            // A forwarder that already ended (the client lagged too far, say)
            // forwards nothing, so subscribing again must replace it.
            Some(id) if subscribed.get(id).is_some_and(|sub| !sub.forwarder.is_finished()) => {
                send(ok(&req.id, json!({ "subscribed": id, "duplicate": true })))
            }
            Some(id) => match manager.subscribe(id) {
                Some(mut rx) => {
                    let flow = req.flow.unwrap_or(false).then(|| manager.flow_client(id)).flatten().map(Arc::new);
                    let seat = flow.clone();
                    // The size the terminal has now, which may be another
                    // client's: this one draws at it until it claims its own.
                    // Before the replay, which only makes sense at that size.
                    if let Some((rows, cols)) = manager.size(id) {
                        send(json!({ "event": "terminal.size", "pty_id": id, "rows": rows, "cols": cols }).to_string());
                    }
                    if let Some(scrollback) = manager.scrollback(id) {
                        if !scrollback.is_empty() {
                            if let Some(flow) = &flow { flow.sent(scrollback.encode_utf16().count()) }
                            send(json!({ "event": "terminal.output", "pty_id": id, "data": scrollback }).to_string());
                        }
                    }
                    send(ok(&req.id, json!({ "subscribed": id })));
                    let out = out.clone();
                    let pty_id = id.clone();
                    let backlog = subscribed.backlog.clone();
                    let forwarder = tokio::spawn(async move {
                        loop {
                            match rx.recv().await {
                                Ok(PtyEvent::Output(text)) => {
                                    // The client is not reading: wait for room. Meanwhile
                                    // the terminal runs ahead, and past its own buffer this
                                    // forwarder lags and ends, as on any lag.
                                    while backlog.load(std::sync::atomic::Ordering::SeqCst) > BACKLOG_CAP {
                                        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                                    }
                                    if let Some(flow) = &flow { flow.sent(text.encode_utf16().count()) }
                                    // The connection is gone: stop, so its flow seat
                                    // is released instead of pausing the terminal.
                                    let line = json!({ "event": "terminal.output", "pty_id": pty_id, "data": text }).to_string();
                                    backlog.fetch_add(line.len(), std::sync::atomic::Ordering::SeqCst);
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
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                                Err(_) => break,
                            }
                        }
                    });
                    subscribed.insert(id.clone(), Subscription { flow: seat, forwarder: forwarder.abort_handle() });
                }
                None => send(fail(&req.id, "pty not found".into())),
            },
            None => send(fail(&req.id, "pty_id required".into())),
        },

        cmd if cmd.starts_with("tasks.") => tasks::dispatch(cmd, &req, manager, &send),

        cmd if cmd.starts_with("docker.") => docker::dispatch(cmd, &req, &send),


        cmd if cmd.starts_with("review.") => review::dispatch(cmd, &req, &send, out, review_tasks),

        "remote.start" => {
            let port = req.port.unwrap_or(7879);
            let remote = remote.clone();
            let manager = manager.clone();
            let token = req.token.clone();
            let use_tailscale = req.use_tailscale.unwrap_or(false);
            let out = out.clone();
            let id = req.id.clone();
            tokio::spawn(async move {
                match remote.start(manager, port, token, use_tailscale).await {
                    Ok(info) => { let _ = out.send(ok(&id, serde_json::to_value(&info).unwrap_or(Value::Null))); }
                    Err(e) => { let _ = out.send(fail(&id, e)); }
                }
            });
        }

        "remote.stop" => {
            remote.stop();
            send(ok(&req.id, json!({ "running": false })));
        }

        "shared.subscribe" => {
            // Ends with the connection, not with the next piece of news.
            review_tasks.push(shared::subscribe(out.clone()));
            send(ok(&req.id, json!({})));
        }
        "activity.subscribe" => {
            // Ends with the connection, not with the next piece of news.
            review_tasks.push(activity::subscribe(out.clone()));
            send(ok(&req.id, json!({})));
        }
        "ci.subscribe" => {
            // Ends with the connection, not with the next piece of news.
            review_tasks.push(crate::pull_requests::subscribe(out.clone()));
            send(ok(&req.id, json!({})));
        }
        "remote.status" => {
            let info = remote.status();
            send(ok(&req.id, serde_json::to_value(&info).unwrap_or(Value::Null)));
        }

        #[cfg(unix)]
        "daemon.upgrade" => match req.binary.clone() {
            Some(binary) => {
                send(ok(&req.id, json!({})));
                let manager = manager.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(tokio::time::Duration::from_millis(30)).await;
                    eprintln!("bento-daemon: {}", crate::upgrade::become_binary(&manager, &binary));
                });
            }
            None => send(fail(&req.id, "binary required".into())),
        },

        "daemon.shutdown" => {
            send(ok(&req.id, json!({})));
            tokio::spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(30)).await;
                std::process::exit(0);
            });
        }

        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}

impl Request {
    /// The base a review or a fixup compares against: the one asked for, else
    /// the repo's own (`bento_review::branches::review_base`), never a name
    /// written in here.
    pub(crate) fn base_or_default(&self, cwd: &str) -> String {
        bento_review::branches::base_or_review_base(self.base.as_deref(), cwd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;
    use super::conn::runs_tools;

    /// What runs git, gh or docker is answered off the connection's loop:
    /// a push waiting on the network held up typing in every terminal.
    #[test]
    fn commands_that_run_tools_leave_the_connection_loop() {
        assert!(runs_tools("tasks.push"));
        assert!(runs_tools("review.prs"));
        assert!(runs_tools("docker.list"));
        assert!(runs_tools("projects.list"));
        // Streamed: they already run apart, and end with the connection.
        assert!(!runs_tools("review.run"));
        assert!(!runs_tools("review.ask"));
        assert!(!runs_tools("terminal.write"));
        assert!(!runs_tools("daemon.status"));
    }

    /// A client that subscribed to every kind of news and went away is let
    /// go: its connection used to stay open until news arrived, which for
    /// idle terminals could be never.
    #[tokio::test]
    async fn a_connection_ends_when_its_subscribed_client_goes_away() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut client = TcpStream::connect(addr).await.unwrap();
        let (socket, _) = listener.accept().await.unwrap();
        let served = tokio::spawn(conn::handle_conn(socket, PtyManager::new(), RemoteControl::default()));

        for cmd in ["shared.subscribe", "activity.subscribe", "ci.subscribe"] {
            client.write_all(format!("{{\"id\":\"1\",\"cmd\":\"{cmd}\"}}\n").as_bytes()).await.unwrap();
        }
        // Read what it was told, so it leaves cleanly, as clients do.
        let mut replies = BufReader::new(&mut client).lines();
        for _ in 0..3 {
            replies.next_line().await.unwrap();
        }
        drop(client);

        let ended = tokio::time::timeout(std::time::Duration::from_secs(2), served).await;
        assert!(ended.is_ok(), "the connection was kept after its client left");
    }

    fn request(body: Value) -> Request {
        serde_json::from_value(body).expect("request")
    }

    #[test]
    fn without_a_base_a_review_compares_against_the_repo_s_own() {
        let root = std::env::temp_dir().join(format!("bento-ipc-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&root).status().unwrap().success());
        git(&["init", "-q", "-b", "master"]);
        git(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "first"]);
        let cwd = root.to_string_lossy().to_string();

        assert_eq!(request(json!({ "cmd": "review.files" })).base_or_default(&cwd), "master", "not a \"main\" it does not have");
        assert_eq!(request(json!({ "cmd": "review.files", "base": "develop" })).base_or_default(&cwd), "develop");
        assert_eq!(request(json!({ "cmd": "review.files", "base": "" })).base_or_default(&cwd), "master");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The desktop subscribes on every `pty_spawn`, so the same connection asks
    /// for the same terminal once per panel showing it. Each extra forwarder
    /// used to repeat every chunk, which painted the shell's echo two or three
    /// times over itself.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_connection_subscribed_twice_receives_each_chunk_once() {
        let manager = PtyManager::default();
        let remote = RemoteControl::default();
        let (id, _) = manager
            .open(OpenOptions {
                // Stays alive a moment: an exited terminal is reaped, and on a
                // loaded machine a bare `echo` could be gone before the subscribe.
                command: Some(vec!["/bin/sh".into(), "-c".into(), "echo MARCA; sleep 1".into()]),
                ..OpenOptions::default()
            })
            .expect("pty");
        let (out, mut out_rx) = mpsc::unbounded_channel();
        let mut review_tasks = Vec::new();
        let mut subscribed = Subscriptions::new();

        for _ in 0..2 {
            dispatch(
                request(json!({ "cmd": "terminal.subscribe", "pty_id": id })),
                &manager,
                &remote,
                &out,
                &mut review_tasks,
                &mut subscribed,
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(600));

        let mut marks = 0;
        while let Ok(line) = out_rx.try_recv() {
            let event: Value = serde_json::from_str(&line).expect("json");
            if event.get("event").and_then(Value::as_str) == Some("terminal.output") {
                marks += event.get("data").and_then(Value::as_str).unwrap_or("").matches("MARCA").count();
            }
        }
        let _ = manager.close(&id);

        assert_eq!(marks, 1, "the output reached the connection {marks} times");
    }

    /// A client that stops reading (`bento attach` suspended with Ctrl-Z)
    /// while a program floods its terminal used to grow the daemon's memory
    /// without end: what waits for it is capped, and past that it falls behind.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_waits_for_a_client_that_does_not_read_is_capped() {
        let manager = PtyManager::new();
        let remote = RemoteControl::default();
        let (id, _) = manager
            .open(OpenOptions { command: Some(vec!["yes".into(), "a flood nobody reads".into()]), ..OpenOptions::default() })
            .expect("pty");
        let (out, mut out_rx) = mpsc::unbounded_channel();
        let mut subscribed = Subscriptions::new();
        dispatch(
            request(json!({ "cmd": "terminal.subscribe", "pty_id": id })),
            &manager,
            &remote,
            &out,
            &mut Vec::new(),
            &mut subscribed,
        );
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let mut queued = 0;
        while let Ok(line) = out_rx.try_recv() {
            queued += line.len();
        }
        let _ = manager.close(&id);
        assert!(queued <= BACKLOG_CAP + 64 * 1024, "{queued} bytes waited for a client that never read");
    }

    fn drain_output(out_rx: &mut mpsc::UnboundedReceiver<String>) -> usize {
        let mut chars = 0;
        while let Ok(line) = out_rx.try_recv() {
            let event: Value = serde_json::from_str(&line).expect("json");
            if event.get("event").and_then(Value::as_str) == Some("terminal.output") {
                chars += event.get("data").and_then(Value::as_str).unwrap_or("").encode_utf16().count();
            }
        }
        chars
    }

    /// A program that floods the terminal used to queue everything in the
    /// desktop's webview (>1 GB). With flow control the daemon stops reading
    /// until the client acks what it painted.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_flow_client_that_does_not_ack_stops_the_flood() {
        let manager = PtyManager::default();
        let remote = RemoteControl::default();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sh".into(), "-c".into(), "head -c 8000000 /dev/zero | tr '\\0' a".into()]),
                ..OpenOptions::default()
            })
            .expect("pty");
        let (out, mut out_rx) = mpsc::unbounded_channel();
        let mut review_tasks = Vec::new();
        let mut subscribed = Subscriptions::new();
        let mut run = |body: Value| dispatch(request(body), &manager, &remote, &out, &mut review_tasks, &mut subscribed);

        run(json!({ "cmd": "terminal.subscribe", "pty_id": id, "flow": true }));
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let unacked = drain_output(&mut out_rx);

        run(json!({ "cmd": "terminal.ack", "pty_id": id, "chars": unacked }));
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let after_ack = drain_output(&mut out_rx);
        let _ = manager.close(&id);

        assert!(unacked > 0, "no output at all");
        assert!(unacked < 2_000_000, "{unacked} chars sent without any ack");
        assert!(after_ack > 0, "the ack did not resume the terminal");
    }

    /// Closing a panel detaches from its terminal without killing it. The
    /// connection must then stop getting its output and stop holding it back:
    /// unacked output would otherwise pause a program nobody is drawing. And a
    /// panel opened on it later must get the scrollback again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unsubscribed_connection_no_longer_holds_the_terminal_back() {
        let manager = PtyManager::default();
        let remote = RemoteControl::default();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sh".into(), "-c".into(), "head -c 8000000 /dev/zero | tr '\\0' a; echo; echo FIN; sleep 5".into()]),
                ..OpenOptions::default()
            })
            .expect("pty");
        let (out, mut out_rx) = mpsc::unbounded_channel();
        let mut review_tasks = Vec::new();
        let mut subscribed = Subscriptions::new();
        let mut run = |body: Value| dispatch(request(body), &manager, &remote, &out, &mut review_tasks, &mut subscribed);

        run(json!({ "cmd": "terminal.subscribe", "pty_id": id, "flow": true }));
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
        run(json!({ "cmd": "terminal.unsubscribe", "pty_id": id }));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        drain_output(&mut out_rx);
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        let while_detached = drain_output(&mut out_rx);

        run(json!({ "cmd": "terminal.subscribe", "pty_id": id }));
        let mut replay = String::new();
        while let Ok(line) = out_rx.try_recv() {
            let event: Value = serde_json::from_str(&line).expect("json");
            if event.get("event").and_then(Value::as_str) == Some("terminal.output") {
                replay.push_str(event.get("data").and_then(Value::as_str).unwrap_or(""));
            }
        }
        let _ = manager.close(&id);

        assert_eq!(while_detached, 0, "{while_detached} chars still reached the detached connection");
        assert!(replay.contains("FIN"), "the program did not run to the end while detached, or no replay on resubscribe");
    }

    /// Clients reuse a running daemon instead of replacing it, so they need to
    /// know when it is running a binary that has since been rebuilt.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_status_says_whether_the_running_binary_was_replaced() {
        let manager = PtyManager::default();
        let remote = RemoteControl::default();
        let (out, mut out_rx) = mpsc::unbounded_channel();

        dispatch(
            request(json!({ "id": "1", "cmd": "daemon.status" })),
            &manager,
            &remote,
            &out,
            &mut Vec::new(),
            &mut Subscriptions::new(),
        );

        let reply: Value = serde_json::from_str(&out_rx.try_recv().expect("reply")).expect("json");
        // This test binary was built before it started, so it is current.
        assert_eq!(reply["data"]["stale"], json!(false));
        // Clients replace a daemon that speaks another protocol, and stop it by pid.
        assert_eq!(reply["data"]["protocol"], json!(bento_core::daemon_process::PROTOCOL));
        assert_eq!(reply["data"]["pid"], json!(std::process::id()));
    }
}
