//! Requests made off the event loop. Awaiting one inline froze the panel for
//! as long as the daemon (or GitHub behind it) took: no frame, keys piling up
//! and all firing at once when it answered.

use std::future::Future;
use tokio::sync::mpsc;

/// One request at a time: a periodic read that is still out is not asked
/// for again.
pub(super) struct InFlight<T> {
    sender: mpsc::UnboundedSender<T>,
    arriving: mpsc::UnboundedReceiver<T>,
    busy: bool,
}

impl<T: Send + 'static> Default for InFlight<T> {
    fn default() -> Self {
        let (sender, arriving) = mpsc::unbounded_channel();
        Self { sender, arriving, busy: false }
    }
}

impl<T: Send + 'static> InFlight<T> {
    /// Starts `work` unless one is still out. False when one was.
    pub(super) fn start(&mut self, work: impl Future<Output = T> + Send + 'static) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        let sender = self.sender.clone();
        tokio::spawn(async move {
            let _ = sender.send(work.await);
        });
        true
    }

    /// What the request brought, once it is in; never while none is out.
    /// Safe to drop while waiting: what arrives stays for the next call.
    pub(super) async fn arrived(&mut self) -> T {
        if !self.busy {
            return std::future::pending().await;
        }
        let Some(result) = self.arriving.recv().await else { return std::future::pending().await };
        self.busy = false;
        result
    }
}

/// The latest request wins: one asked for a row the user already left is
/// dropped when it lands.
pub(super) struct Latest<T> {
    sender: mpsc::UnboundedSender<(u64, T)>,
    arriving: mpsc::UnboundedReceiver<(u64, T)>,
    current: u64,
    waiting: bool,
}

impl<T: Send + 'static> Default for Latest<T> {
    fn default() -> Self {
        let (sender, arriving) = mpsc::unbounded_channel();
        Self { sender, arriving, current: 0, waiting: false }
    }
}

impl<T: Send + 'static> Latest<T> {
    /// Starts `work`; whatever was out before it no longer counts.
    pub(super) fn start(&mut self, work: impl Future<Output = T> + Send + 'static) {
        self.current += 1;
        self.waiting = true;
        let (sender, turn) = (self.sender.clone(), self.current);
        tokio::spawn(async move {
            let _ = sender.send((turn, work.await));
        });
    }

    /// What the latest request brought; never while none is out.
    pub(super) async fn arrived(&mut self) -> T {
        loop {
            if !self.waiting {
                return std::future::pending().await;
            }
            let Some((turn, result)) = self.arriving.recv().await else { return std::future::pending().await };
            if turn != self.current {
                continue;
            }
            self.waiting = false;
            return result;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn soon<T>(future: impl Future<Output = T>) -> Option<T> {
        tokio::time::timeout(Duration::from_millis(200), future).await.ok()
    }

    #[tokio::test]
    async fn a_read_still_out_is_not_asked_for_again() {
        let mut listing = InFlight::default();
        assert!(listing.start(async { 1 }));
        assert!(!listing.start(async { 2 }), "the first one is still out");
        assert_eq!(soon(listing.arrived()).await, Some(1));
        assert!(listing.start(async { 3 }), "once in, it can be asked again");
        assert_eq!(soon(listing.arrived()).await, Some(3));
    }

    #[tokio::test]
    async fn nothing_arrives_when_nothing_was_asked() {
        let mut listing: InFlight<u8> = InFlight::default();
        assert_eq!(soon(listing.arrived()).await, None);
    }

    #[tokio::test]
    async fn an_answer_for_a_row_already_left_is_dropped() {
        let mut detail = Latest::default();
        detail.start(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            "the row left"
        });
        detail.start(async { "the row picked" });
        assert_eq!(soon(detail.arrived()).await, Some("the row picked"));
        assert_eq!(soon(detail.arrived()).await, None, "the late one never shows");
    }
}
