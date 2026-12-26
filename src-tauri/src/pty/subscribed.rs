//! The terminals this app shows, so a new connection to the daemon (after it
//! restarted, or was upgraded in place) subscribes to them again: without it
//! every open terminal went silent until reopened.

use std::collections::BTreeSet;
use std::sync::Mutex;

/// The ids of the terminals on screen.
#[derive(Default)]
pub(super) struct Subscribed(Mutex<BTreeSet<String>>);

impl Subscribed {
    pub(super) fn remember(&self, id: &str) {
        if let Ok(mut ids) = self.0.lock() {
            ids.insert(id.to_string());
        }
    }

    pub(super) fn forget(&self, id: &str) {
        if let Ok(mut ids) = self.0.lock() {
            ids.remove(id);
        }
    }

    pub(super) fn ids(&self) -> Vec<String> {
        let Ok(ids) = self.0.lock() else { return Vec::new() };
        let mut list = Vec::new();
        for id in ids.iter() {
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
        shown.remember("pty-2");
        shown.remember("pty-1");
        shown.remember("pty-1");
        assert_eq!(shown.ids(), vec!["pty-1".to_string(), "pty-2".to_string()]);
        let first: serde_json::Value = serde_json::from_str(&subscribe_line("pty-1")).unwrap();
        assert_eq!(first, serde_json::json!({ "cmd": "terminal.subscribe", "pty_id": "pty-1", "flow": true }));
    }

    #[test]
    fn a_terminal_no_longer_shown_is_not_subscribed_again() {
        let shown = Subscribed::default();
        shown.remember("pty-1");
        shown.remember("pty-2");
        shown.forget("pty-1");
        assert_eq!(shown.ids(), vec!["pty-2".to_string()]);
    }
}
