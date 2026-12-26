//! The live connection to one terminal while it is attached: its bytes and
//! size from the daemon, and what is typed back; and the live preview of the
//! terminal selected on the list.

use crossterm::event::KeyEvent;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use super::terminal_keys::{key_event_to_bytes, paste_bytes};

/// A live connection to one pty. Unlike the previous inline attach, it does
/// not own the screen or the event loop: it hands the remote bytes to the
/// caller, which feeds them to an emulator and paints them inside the panel.
pub(super) struct Session {
    pty_id: String,
    out_tx: tokio::sync::mpsc::UnboundedSender<String>,
    /// What the terminal does, in the order it happened: output only makes
    /// sense drawn at the size announced before it.
    pub(super) events_rx: tokio::sync::mpsc::UnboundedReceiver<SessionEvent>,
    pub(super) exit_rx: tokio::sync::oneshot::Receiver<()>,
    /// The size that fits this panel, and the one the terminal really has. The
    /// same terminal can be open in the app and on the phone: it has ONE size,
    /// every client draws at it, and the one being used asks for its own.
    own: (u16, u16),
    pub(super) shared: Option<(u16, u16)>,
    writer: tokio::task::JoinHandle<()>,
}

pub(super) enum SessionEvent {
    Output(Vec<u8>),
    /// The size the daemon says the terminal has now.
    Size(u16, u16),
}

/// Whether this client must ask for its own size before sending input: the
/// terminal is known to be at another client's.
fn needs_claim(own: (u16, u16), shared: Option<(u16, u16)>) -> bool {
    shared.is_some_and(|size| size != own)
}

/// The selected terminal shown live while only browsing the list. Read-only,
/// and it never asks for a size: looking at a terminal must not resize it under
/// the client that is using it.
pub(super) struct Preview {
    pub(super) pty_id: String,
    pub(super) session: Session,
    pub(super) screen: super::screen::Screen,
}

impl Preview {
    pub(super) async fn open(pty_id: &str) -> Option<Self> {
        let session = Session::open(pty_id, None).await.ok()?;
        Some(Self { pty_id: pty_id.to_string(), session, screen: super::screen::Screen::new(0, 0) })
    }

    /// Applies the next thing the terminal does. Without a preview (or once its
    /// terminal is gone) there is nothing to wait for, so it never resolves.
    pub(super) async fn changed(preview: &mut Option<Self>) {
        let Some(preview) = preview else { return std::future::pending().await };
        let Some(first) = preview.session.events_rx.recv().await else { return std::future::pending().await };
        // What already arrived after it too: one redraw for all of it.
        let mut events = vec![first];
        events.extend(waiting(&mut preview.session.events_rx, DRAW_AFTER));
        for event in events {
            match event {
                SessionEvent::Output(bytes) => preview.screen.feed(&bytes),
                SessionEvent::Size(rows, cols) => { preview.screen.resize(rows, cols); }
            }
        }
    }
}

impl Session {
    pub(super) async fn connect(id: &str, rows: u16, cols: u16) -> std::io::Result<Self> {
        Self::open(id, Some((rows, cols))).await
    }

    /// Subscribes to a terminal. With `claim` it also asks the terminal to take
    /// that size, which is what a client that is going to be used does.
    async fn open(id: &str, claim: Option<(u16, u16)>) -> std::io::Result<Self> {
        let stream = TcpStream::connect(crate::addr()).await?;
        let (read_half, write_half) = stream.into_split();

        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let writer = tokio::spawn(async move {
            let mut write_half = write_half;
            while let Some(line) = out_rx.recv().await {
                if write_half.write_all(line.as_bytes()).await.is_err() { break; }
                if write_half.write_all(b"\n").await.is_err() { break; }
            }
        });

        let _ = out_tx.send(json!({ "id": "1", "cmd": "terminal.subscribe", "pty_id": id }).to_string());
        // Sized to the panel's inner area, not the whole window: the remote
        // program must wrap its lines to the box it is drawn in.
        if let Some((rows, cols)) = claim {
            let _ = out_tx.send(json!({ "cmd": "terminal.resize", "pty_id": id, "rows": rows, "cols": cols }).to_string());
        }

        let (events_tx, events_rx) = tokio::sync::mpsc::unbounded_channel::<SessionEvent>();
        let (exit_tx, exit_rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            let mut lines = BufReader::new(read_half).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                match value.get("event").and_then(Value::as_str) {
                    Some("terminal.output") => {
                        if let Some(data) = value.get("data").and_then(Value::as_str) {
                            if events_tx.send(SessionEvent::Output(data.as_bytes().to_vec())).is_err() { break; }
                        }
                    }
                    Some("terminal.size") => {
                        let cells = |key: &str| value.get(key).and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok());
                        if let (Some(rows), Some(cols)) = (cells("rows"), cells("cols")) {
                            let _ = events_tx.send(SessionEvent::Size(rows, cols));
                        }
                    }
                    Some("terminal.exit") => break,
                    _ => {}
                }
            }
            let _ = exit_tx.send(());
        });

        Ok(Self { pty_id: id.to_string(), out_tx, events_rx, exit_rx, own: claim.unwrap_or_default(), shared: None, writer })
    }

    /// Pasted text, whole: see `paste_bytes`.
    pub(super) fn paste(&self, text: &str, bracketed: bool) {
        self.write(paste_bytes(text, bracketed));
    }

    pub(super) fn send_key(&self, key: KeyEvent) {
        self.write(key_event_to_bytes(key));
    }

    /// Raw bytes to the pty — the encoded mouse events go through here, since
    /// they are input like any other.
    pub(super) fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        // Typing here makes this the client in use: take the terminal back to
        // this panel's size if another client had it at its own.
        if needs_claim(self.own, self.shared) {
            self.send_size();
        }
        if let Ok(text) = String::from_utf8(bytes) {
            let _ = self
                .out_tx
                .send(json!({ "cmd": "terminal.write", "pty_id": self.pty_id, "data": text }).to_string());
        }
    }

    /// What arrived from the terminal, onto `screen`. In order: the output
    /// that follows a size was painted for it.
    /// `event` and what already arrived after it, onto `screen` before it is
    /// drawn again (`waiting`).
    pub(super) fn apply_waiting(&mut self, event: SessionEvent, screen: &mut super::screen::Screen) {
        self.apply(event, screen);
        for more in waiting(&mut self.events_rx, DRAW_AFTER) {
            self.apply(more, screen);
        }
    }

    pub(super) fn apply(&mut self, event: SessionEvent, screen: &mut super::screen::Screen) {
        match event {
            SessionEvent::Output(bytes) => screen.feed(&bytes),
            SessionEvent::Size(rows, cols) => {
                self.shared = Some((rows, cols));
                screen.resize(rows, cols);
            }
        }
    }

    /// The panel changed size: ask the terminal to follow it.
    pub(super) fn resize(&mut self, rows: u16, cols: u16) {
        self.own = (rows, cols);
        self.send_size();
    }

    fn send_size(&self) {
        let (rows, cols) = self.own;
        let _ = self
            .out_tx
            .send(json!({ "cmd": "terminal.resize", "pty_id": self.pty_id, "rows": rows, "cols": cols }).to_string());
    }

    pub(super) fn own_size(&self) -> (u16, u16) {
        self.own
    }

    /// The grid to draw: the terminal's real size once known, so what an agent
    /// paints for another client's size lands in the same cells here.
    pub(super) fn grid(&self) -> (u16, u16) {
        self.shared.unwrap_or(self.own)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.writer.abort();
    }
}

/// How many waiting events are taken before the screen is drawn again: a
/// program that never stops printing must not keep it from being drawn.
pub(super) const DRAW_AFTER: usize = 256;

/// What already arrived on `rx`, up to `limit`, without waiting for more:
/// painted together, one redraw for all of it rather than one per chunk.
pub(super) fn waiting<T>(rx: &mut tokio::sync::mpsc::UnboundedReceiver<T>, limit: usize) -> Vec<T> {
    let mut taken = Vec::new();
    while taken.len() < limit {
        let Ok(next) = rx.try_recv() else { break };
        taken.push(next);
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flood of output used to cost one full redraw per chunk: what is
    /// already waiting goes onto the screen before the next one.
    #[tokio::test]
    async fn what_already_arrived_is_taken_together_up_to_a_limit() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        for chunk in 0..10 {
            tx.send(chunk).unwrap();
        }
        assert_eq!(waiting(&mut rx, 4), vec![0, 1, 2, 3]);
        assert_eq!(waiting(&mut rx, 100), vec![4, 5, 6, 7, 8, 9]);
        assert!(waiting(&mut rx, 100).is_empty());
    }

    #[test]
    fn input_takes_the_terminal_back_only_from_another_clients_size() {
        assert!(needs_claim((40, 120), Some((24, 80))));
        assert!(!needs_claim((40, 120), Some((40, 120))));
        // Unknown size: the connect already asked for ours.
        assert!(!needs_claim((40, 120), None));
    }
}
