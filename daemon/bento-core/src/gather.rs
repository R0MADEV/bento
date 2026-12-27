//! A terminal's output as a client is sent it: whatever is already waiting
//! behind a chunk goes with it, so a busy program reaches a phone or the
//! desktop as a few messages a second and not as one per 4 KB read. Nothing
//! waits for more to arrive: only what is already there is merged.

use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};

use crate::PtyEvent;

/// Most output merged into one message, so a flood still paints steadily.
pub const GATHER_CAP: usize = 64 * 1024;

/// `first` with the output already waiting behind it, and the event that
/// stopped the merge (a resize, an exit, a lag), to be handled after it.
pub fn gather(first: String, rx: &mut broadcast::Receiver<PtyEvent>) -> (String, Option<Result<PtyEvent, RecvError>>) {
    let mut text = first;
    while text.len() < GATHER_CAP {
        match rx.try_recv() {
            Ok(PtyEvent::Output(more)) => text.push_str(&more),
            Ok(other) => return (text, Some(Ok(other))),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Lagged(missed)) => return (text, Some(Err(RecvError::Lagged(missed)))),
            Err(TryRecvError::Closed) => return (text, Some(Err(RecvError::Closed))),
        }
    }
    (text, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_already_waiting_goes_with_the_first_chunk() {
        let (tx, mut rx) = broadcast::channel(16);
        for chunk in ["b", "c"] {
            tx.send(PtyEvent::Output(chunk.into())).unwrap();
        }
        let (text, next) = gather("a".into(), &mut rx);
        assert_eq!(text, "abc");
        assert!(next.is_none());
    }

    #[test]
    fn an_event_that_is_not_output_stops_the_merge_and_is_handed_back() {
        let (tx, mut rx) = broadcast::channel(16);
        tx.send(PtyEvent::Output("b".into())).unwrap();
        tx.send(PtyEvent::Resized { rows: 10, cols: 20 }).unwrap();
        tx.send(PtyEvent::Output("c".into())).unwrap();
        let (text, next) = gather("a".into(), &mut rx);
        assert_eq!(text, "ab");
        assert!(matches!(next, Some(Ok(PtyEvent::Resized { rows: 10, cols: 20 }))));
    }

    #[test]
    fn a_merge_stops_at_its_cap() {
        let (tx, mut rx) = broadcast::channel(16);
        tx.send(PtyEvent::Output("x".repeat(GATHER_CAP))).unwrap();
        tx.send(PtyEvent::Output("late".into())).unwrap();
        let (text, next) = gather("a".into(), &mut rx);
        assert_eq!(text.len(), GATHER_CAP + 1);
        assert!(next.is_none());
    }

    #[test]
    fn a_lag_is_handed_back_as_a_lag() {
        let (tx, mut rx) = broadcast::channel(2);
        for chunk in ["1", "2", "3", "4"] {
            tx.send(PtyEvent::Output(chunk.into())).unwrap();
        }
        let (text, next) = gather("a".into(), &mut rx);
        assert_eq!(text, "a");
        assert!(matches!(next, Some(Err(RecvError::Lagged(_)))));
    }
}
