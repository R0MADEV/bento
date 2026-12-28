//! Filing a review run: the daemon names the run and keeps its document,
//! for every client, the desktop's included. A client that goes away stops
//! the agents, but whatever they had written is still filed.

use bento_review::engine::{CancelToken, ReviewEvent};

use super::{now_iso8601, save_checkpoint, Checkpoint};

/// Where a run's document is filed: its repo, what it compared, its id.
pub(super) struct Filing {
    pub(super) cwd: String,
    pub(super) base: String,
    pub(super) branch: Option<String>,
    pub(super) run_id: String,
}

impl Filing {
    /// Saves the finished document, with the session that can answer
    /// questions about it. A blank one would hide the branch's last review.
    pub(super) fn file(&self, document: &str, session: Option<(String, String)>) {
        if document.trim().is_empty() {
            return;
        }
        let (session_agent, session_id) = session.unzip();
        let cp = Checkpoint {
            cwd: self.cwd.clone(),
            base: self.base.clone(),
            content: document.to_string(),
            saved_at: now_iso8601(),
            session_id,
            session_agent,
            branch: self.branch.clone(),
            commit: None,
            run_id: Some(self.run_id.clone()), project: None,
        };
        let _ = save_checkpoint(&cp);
    }
}

/// Passes the engine's events to the client as stream lines and files the
/// document with `file`. Once the client is gone the review is cancelled, but
/// the events keep being read: the partial document the engine sends on its
/// way out is exactly the one worth keeping.
pub(super) async fn forward(
    mut events: tokio::sync::mpsc::Receiver<ReviewEvent>,
    tx: tokio::sync::mpsc::Sender<String>,
    cancel: CancelToken,
    mut file: impl FnMut(&str, Option<(String, String)>),
) {
    let mut session: Option<(String, String)> = None;
    let mut listening = true;
    while let Some(event) = events.recv().await {
        match &event {
            ReviewEvent::Session { agent, id } => session = Some((agent.clone(), id.clone())),
            ReviewEvent::Document(document) => file(document, session.clone()),
            _ => {}
        }
        if !listening {
            continue;
        }
        if tx.send(bento_review::stream::line_of(&event)).await.is_err() {
            // The client is gone: stop the agents rather than finish a
            // report nobody will read.
            cancel.cancel();
            listening = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_client_that_leaves_cancels_the_review_but_its_document_is_filed() {
        let (events_tx, events) = tokio::sync::mpsc::channel(8);
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        drop(rx);
        let cancel = CancelToken::default();
        let mut filed = Vec::new();

        events_tx.send(ReviewEvent::Content("half a finding".into())).await.unwrap();
        events_tx.send(ReviewEvent::Session { agent: "codex".into(), id: "s-1".into() }).await.unwrap();
        events_tx.send(ReviewEvent::Document("# Partial".into())).await.unwrap();
        drop(events_tx);
        forward(events, tx, cancel.clone(), |document, session| filed.push((document.to_string(), session))).await;

        assert!(cancel.is_cancelled(), "nobody reads it: the agents stop");
        assert_eq!(filed, [("# Partial".to_string(), Some(("codex".to_string(), "s-1".to_string())))]);
    }

    #[tokio::test]
    async fn a_client_that_stays_gets_every_line() {
        let (events_tx, events) = tokio::sync::mpsc::channel(8);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        events_tx.send(ReviewEvent::Content("a finding".into())).await.unwrap();
        drop(events_tx);
        forward(events, tx, CancelToken::default(), |_, _| {}).await;
        assert_eq!(rx.recv().await.as_deref(), Some("a finding"));
    }
}
