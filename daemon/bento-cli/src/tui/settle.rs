//! A choice that has to stay put before it is acted on. Holding an arrow
//! walks rows faster than each one's detail (a terminal to connect to, a log
//! to read) can arrive: each was fetched on the way, the key repeats queued,
//! and the selection kept moving after the key was let go.

use std::time::{Duration, Instant};

/// How long a row has to stay picked before its detail is fetched.
pub(super) const SETTLE: Duration = Duration::from_millis(80);

pub(super) struct Settle<K> {
    wanted: Option<(K, Instant)>,
}

impl<K> Default for Settle<K> {
    fn default() -> Self {
        Self { wanted: None }
    }
}

impl<K: PartialEq> Settle<K> {
    /// `key` is what is picked now. The wait starts again only when it is
    /// another than the one already waited for.
    pub(super) fn want(&mut self, key: K, now: Instant) {
        let is_waited_for = self.wanted.as_ref().is_some_and(|(wanted, _)| *wanted == key);
        if is_waited_for {
            return;
        }
        self.wanted = Some((key, now + SETTLE));
    }

    /// Nothing is waited for any more.
    pub(super) fn forget(&mut self) {
        self.wanted = None;
    }

    /// When the one waited for is due; none when nothing is.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.wanted.as_ref().map(|(_, due)| *due)
    }

    /// The one picked, once it stayed picked long enough; it is then no
    /// longer waited for.
    pub(super) fn take_due(&mut self, now: Instant) -> Option<K> {
        let is_due = self.wanted.as_ref().is_some_and(|(_, due)| *due <= now);
        if !is_due {
            return None;
        }
        self.wanted.take().map(|(key, _)| key)
    }
}

/// Waits until `deadline`; forever when there is none.
pub(super) async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(due) => tokio::time::sleep_until(due.into()).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_walked_past_is_never_fetched() {
        let start = Instant::now();
        let mut settle = Settle::default();
        settle.want("a", start);
        settle.want("b", start + Duration::from_millis(50));
        assert_eq!(settle.take_due(start + SETTLE), None, "b was picked later");
        assert_eq!(settle.take_due(start + Duration::from_millis(50) + SETTLE), Some("b"));
        assert_eq!(settle.take_due(start + Duration::from_secs(1)), None, "taken, it is no longer waited for");
    }

    #[test]
    fn picking_the_same_row_again_does_not_put_it_off() {
        let start = Instant::now();
        let mut settle = Settle::default();
        settle.want("a", start);
        settle.want("a", start + Duration::from_millis(60));
        assert_eq!(settle.deadline(), Some(start + SETTLE));
    }

    #[test]
    fn a_forgotten_row_is_not_fetched() {
        let start = Instant::now();
        let mut settle = Settle::default();
        settle.want("a", start);
        settle.forget();
        assert_eq!((settle.deadline(), settle.take_due(start + SETTLE)), (None, None));
    }

    #[tokio::test]
    async fn the_wait_ends_when_the_row_is_due() {
        let due = Instant::now() + Duration::from_millis(5);
        let waited = tokio::time::timeout(Duration::from_millis(200), until(Some(due))).await;
        assert!(waited.is_ok());
        let forever = tokio::time::timeout(Duration::from_millis(20), until(None)).await;
        assert!(forever.is_err());
    }
}
