//! The terminals this app shows, so a new connection to the daemon (after it
//! restarted, or was upgraded in place) subscribes to them again: without it
//! every open terminal went silent until reopened.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// The terminals on screen, with how many panels follow each: the same
/// terminal may show in two (a task's dock and its hub), and the connection
/// stays subscribed until the last of them lets go.
#[derive(Default)]
pub(super) struct Subscribed(Mutex<BTreeMap<String, usize>>);

impl Subscribed {
    /// One more panel follows `id`. True when it is the first, so the
    /// connection must subscribe.
    pub(super) fn follow(&self, id: &str) -> bool {
        let Ok(mut ids) = self.0.lock() else { return false };
        let count = ids.entry(id.to_string()).or_insert(0);
        *count += 1;
        *count == 1
    }

    /// A panel stops following `id`. True when it was the last, so the
    /// connection must unsubscribe.
    pub(super) fn unfollow(&self, id: &str) -> bool {
        let Ok(mut ids) = self.0.lock() else { return false };
        let Some(count) = ids.get_mut(id) else { return false };
        *count -= 1;
        if *count > 0 {
            return false;
        }
        ids.remove(id);
        true
    }

    /// The terminal is gone: nobody follows it any more.
    pub(super) fn forget(&self, id: &str) {
        if let Ok(mut ids) = self.0.lock() {
            ids.remove(id);
        }
    }

    pub(super) fn ids(&self) -> Vec<String> {
        let Ok(ids) = self.0.lock() else { return Vec::new() };
        let mut list = Vec::new();
        for id in ids.keys() {
            list.push(id.clone());
        }
        list
    }
}

/// What subscribes this app to a terminal's output, with flow control.
pub(super) fn subscribe_line(id: &str) -> String {
    serde_json::json!({ "cmd": "terminal.subscribe", "pty_id": id, "flow": true }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_connection_subscribes_again_to_every_terminal_shown() {
        let shown = Subscribed::default();
        shown.follow("pty-2");
        shown.follow("pty-1");
        assert_eq!(shown.ids(), vec!["pty-1".to_string(), "pty-2".to_string()]);
        let first: serde_json::Value = serde_json::from_str(&subscribe_line("pty-1")).unwrap();
        assert_eq!(first, serde_json::json!({ "cmd": "terminal.subscribe", "pty_id": "pty-1", "flow": true }));
    }

    #[test]
    fn a_terminal_shown_in_two_panels_stays_followed_until_both_let_go() {
        let shown = Subscribed::default();
        assert!(shown.follow("pty-1"));
        assert!(!shown.follow("pty-1"));
        assert!(!shown.unfollow("pty-1"));
        assert_eq!(shown.ids(), vec!["pty-1".to_string()]);
        assert!(shown.unfollow("pty-1"));
        assert!(shown.ids().is_empty());
    }

    #[test]
    fn letting_go_of_a_terminal_not_followed_changes_nothing() {
        let shown = Subscribed::default();
        assert!(!shown.unfollow("pty-1"));
        assert!(shown.ids().is_empty());
    }

    #[test]
    fn a_closed_terminal_is_forgotten_whoever_followed_it() {
        let shown = Subscribed::default();
        shown.follow("pty-1");
        shown.follow("pty-1");
        shown.forget("pty-1");
        assert!(shown.ids().is_empty());
    }

    #[test]
    fn a_terminal_no_longer_shown_is_not_subscribed_again() {
        let shown = Subscribed::default();
        shown.follow("pty-1");
        shown.follow("pty-2");
        shown.unfollow("pty-1");
        assert_eq!(shown.ids(), vec!["pty-2".to_string()]);
    }
}
