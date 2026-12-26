//! `activity.subscribe`: tells a client each time a terminal starts or stops
//! working, waits on the user or calls for them (`bento_core::activity`), so
//! no client has to ask every few seconds whether anything changed.

use std::sync::OnceLock;
use std::time::Duration;

use bento_core::activity::{changed, tone, Seen};
use bento_core::PtyManager;
use serde_json::json;
use tokio::sync::{broadcast, mpsc};

const LOOK_EVERY: Duration = Duration::from_secs(1);

fn changes() -> &'static broadcast::Sender<String> {
    static CHANGES: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    CHANGES.get_or_init(|| broadcast::channel(256).0)
}

/// Looks at every terminal's activity each second, in memory, and tells what
/// moved: it also moves with time alone (working, then waiting, then idle).
pub(crate) fn watch(manager: PtyManager) {
    tokio::spawn(async move {
        let mut before: Vec<Seen> = Vec::new();
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let now = manager.activities();
            for moved in changed(&before, &now) {
                tell(&moved);
            }
            before = now;
        }
    });
}

fn tell(seen: &Seen) {
    let event = json!({
        "event": "terminal.activity",
        "pty_id": seen.id,
        "activity": seen.activity,
        "attention": seen.attention,
        "tone": tone(seen.activity, seen.attention),
    });
    let _ = changes().send(event.to_string());
}

/// Sends `out` a `terminal.activity` event for each change from now on,
/// until the client goes away.
pub(crate) fn subscribe(out: mpsc::UnboundedSender<String>) -> tokio::task::JoinHandle<()> {
    let mut heard = changes().subscribe();
    tokio::spawn(async move {
        loop {
            let event = match heard.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if out.send(event).is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::activity::{Activity, Attention};

    #[tokio::test]
    async fn a_subscribed_client_is_told_how_a_terminal_changed() {
        let (out, mut client) = mpsc::unbounded_channel();
        subscribe(out);
        tokio::task::yield_now().await;

        tell(&Seen { id: "pty-1".into(), activity: Activity::Waiting, attention: Some(Attention::Bell) });

        let event = tokio::time::timeout(Duration::from_secs(2), client.recv()).await.expect("told in time").expect("an event");
        let event: serde_json::Value = serde_json::from_str(&event).unwrap();
        assert_eq!(
            event,
            json!({ "event": "terminal.activity", "pty_id": "pty-1", "activity": "waiting", "attention": "bell", "tone": "calling" })
        );
    }
}
