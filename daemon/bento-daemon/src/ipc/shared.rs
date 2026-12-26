//! `shared.subscribe`: tells a client each time something the clients share
//! under `~/.bento` changes (`bento_core::shared`), whoever wrote it, so the
//! client reads it again instead of showing an old copy.

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::json;
use tokio::sync::{broadcast, mpsc};

const LOOK_EVERY: Duration = Duration::from_secs(1);

fn changes() -> &'static broadcast::Sender<&'static str> {
    static CHANGES: OnceLock<broadcast::Sender<&'static str>> = OnceLock::new();
    CHANGES.get_or_init(|| broadcast::channel(32).0)
}

/// Looks at the shared files every second and tells what changed.
pub(crate) fn watch() {
    tokio::spawn(async move {
        let mut before = bento_core::shared::stamps();
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let now = bento_core::shared::stamps();
            for name in bento_core::shared::changed(&before, &now) {
                tell(name);
            }
            before = now;
        }
    });
}

fn tell(name: &'static str) {
    let _ = changes().send(name);
}

/// Sends `out` a `shared.changed` event for each change from now on, until the
/// client goes away.
pub(crate) fn subscribe(out: mpsc::UnboundedSender<String>) -> tokio::task::JoinHandle<()> {
    let mut heard = changes().subscribe();
    tokio::spawn(async move {
        loop {
            let name = match heard.recv().await {
                Ok(name) => name,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            let event = json!({ "event": "shared.changed", "what": name }).to_string();
            if out.send(event).is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_subscribed_client_is_told_what_changed() {
        let (out, mut client) = mpsc::unbounded_channel();
        subscribe(out);
        tokio::task::yield_now().await;

        tell("task-repos");

        let event = tokio::time::timeout(Duration::from_secs(2), client.recv()).await.expect("told in time").expect("an event");
        let event: serde_json::Value = serde_json::from_str(&event).unwrap();
        assert_eq!(event, json!({ "event": "shared.changed", "what": "task-repos" }));
    }
}
