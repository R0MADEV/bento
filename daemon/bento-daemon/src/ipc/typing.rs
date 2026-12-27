//! What a client types, written to each terminal in order and off the
//! connection's loop. A write blocks while the program doesn't read and its
//! input queue is full (a big paste into a busy program): written inline, it
//! held up everything else the client asked for, every other terminal's
//! keystrokes included.

use std::collections::HashMap;

use bento_core::PtyManager;
use tokio::sync::mpsc;

/// The answer to a write, sent when it is done: (request id, result).
pub(crate) type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

#[derive(Default)]
pub(crate) struct Typing {
    queues: HashMap<String, mpsc::UnboundedSender<(String, Answer)>>,
}

impl Typing {
    /// Queues `data` for terminal `id`; `answer` gets the result once written.
    pub(crate) fn write(&mut self, manager: &PtyManager, id: &str, data: String, answer: Answer) {
        let queue = self.queues.entry(id.to_string()).or_insert_with(|| writer(manager.clone(), id.to_string()));
        if let Err(mpsc::error::SendError((data, answer))) = queue.send((data, answer)) {
            // Its writer ended (the terminal went away): a fresh one answers.
            let fresh = writer(manager.clone(), id.to_string());
            let _ = fresh.send((data, answer));
            self.queues.insert(id.to_string(), fresh);
        }
    }
}

/// One terminal's writes, one after the other, each on a blocking thread so
/// a write the program doesn't read waits there and not on the runtime.
fn writer(manager: PtyManager, id: String) -> mpsc::UnboundedSender<(String, Answer)> {
    let (tx, mut rx) = mpsc::unbounded_channel::<(String, Answer)>();
    tokio::spawn(async move {
        while let Some((data, answer)) = rx.recv().await {
            let manager = manager.clone();
            let id = id.clone();
            let result = tokio::task::spawn_blocking(move || manager.write(&id, &data))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            answer(result);
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::{OpenOptions, PtyEvent};
    use std::time::{Duration, Instant};

    fn quiet() -> Answer {
        Box::new(|_| {})
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_write_the_program_does_not_read_does_not_hold_up_the_client() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-busy".into()), command: Some(vec!["sleep".into(), "30".into()]), ..OpenOptions::default() };
        manager.open(opts).unwrap();
        let mut typing = Typing::default();

        let started = Instant::now();
        typing.write(&manager, "pty-busy", "x".repeat(1 << 20), quiet());
        typing.write(&manager, "pty-busy", "y".into(), quiet());
        let waited = started.elapsed();

        let _ = manager.close("pty-busy");
        assert!(waited < Duration::from_millis(50), "the client waited {waited:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_is_typed_reaches_the_terminal_in_order_and_is_answered() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-echo".into()), command: Some(vec!["cat".into()]), ..OpenOptions::default() };
        manager.open(opts).unwrap();
        let mut events = manager.subscribe("pty-echo").unwrap();
        let mut typing = Typing::default();
        let (done_tx, mut done_rx) = mpsc::unbounded_channel();

        for word in ["one ", "two ", "three\r"] {
            let done = done_tx.clone();
            typing.write(&manager, "pty-echo", word.into(), Box::new(move |result| { let _ = done.send(result); }));
        }
        for _ in 0..3 {
            assert_eq!(tokio::time::timeout(Duration::from_secs(3), done_rx.recv()).await.unwrap(), Some(Ok(())));
        }

        let mut seen = String::new();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !seen.contains("one two three") && Instant::now() < deadline {
            if let Ok(Ok(PtyEvent::Output(text))) = tokio::time::timeout(Duration::from_millis(200), events.recv()).await {
                seen.push_str(&text);
            }
        }
        let _ = manager.close("pty-echo");
        assert!(seen.contains("one two three"), "seen: {seen:?}");
    }

    #[tokio::test]
    async fn a_write_to_a_terminal_that_is_gone_is_answered_with_the_error() {
        let manager = PtyManager::new();
        let mut typing = Typing::default();
        let (done_tx, mut done_rx) = mpsc::unbounded_channel();
        typing.write(&manager, "pty-none", "x".into(), Box::new(move |result| { let _ = done_tx.send(result); }));
        let answer = tokio::time::timeout(Duration::from_secs(3), done_rx.recv()).await.unwrap();
        assert!(matches!(answer, Some(Err(_))));
    }
}
