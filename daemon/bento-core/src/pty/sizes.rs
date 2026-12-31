//! The size each client showing a terminal asked for. A terminal has one
//! size, the last asked for; a client that goes (the phone page closed, a
//! panel let go of it) gives it back to the newest one still showing it,
//! instead of leaving the others drawn at its size.

use std::sync::atomic::{AtomicU64, Ordering};

use super::PtyManager;

/// A size no screen can be is cut down to what one can.
pub(super) fn bounded((rows, cols): (u16, u16)) -> (u16, u16) {
    (rows.min(super::MAX_ROWS), cols.min(super::MAX_COLS))
}

/// A new client's name for its size asks: each connection, each phone page.
pub fn size_client() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// `(client, size)` of each ask, the newest last.
#[derive(Debug, Default)]
pub(super) struct SizeWishes {
    wishes: Vec<(u64, (u16, u16))>,
}

impl SizeWishes {
    /// `client` asks for `size`: it is the newest now.
    pub(super) fn ask(&mut self, client: u64, size: (u16, u16)) {
        self.forget(client);
        self.wishes.push((client, size));
    }

    /// `client` goes. When the size was its (the newest ask), the size to go
    /// back to: the newest left. None otherwise, or with nobody left.
    pub(super) fn leave(&mut self, client: u64) -> Option<(u16, u16)> {
        let (newest, _) = *self.wishes.last()?;
        self.forget(client);
        if newest != client {
            return None;
        }
        let (_, size) = *self.wishes.last()?;
        Some(size)
    }

    fn forget(&mut self, client: u64) {
        self.wishes.retain(|(asked_by, _)| *asked_by != client);
    }
}

impl PtyManager {
    /// Resizes terminal `id` for `client`, remembering it asked.
    pub fn resize_for(&self, id: &str, client: u64, rows: u16, cols: u16) -> Result<(), String> {
        {
            let mut guard = self.instances.lock().unwrap();
            let instance = guard.get_mut(id).ok_or("pty not found")?;
            instance.wishes.ask(client, bounded((rows, cols)));
        }
        self.resize(id, rows, cols)
    }

    /// `client` no longer shows terminal `id`: one at its size goes back to
    /// the newest size another client showing it asked for.
    pub fn leave_size_of(&self, id: &str, client: u64) {
        let back = {
            let mut guard = self.instances.lock().unwrap();
            let Some(instance) = guard.get_mut(id) else { return };
            instance.wishes.leave(client)
        };
        let Some((rows, cols)) = back else { return };
        let _ = self.resize(id, rows, cols);
    }

    /// `client` is gone (its connection closed): every terminal it sized.
    pub fn leave_size(&self, client: u64) {
        let mut ids = Vec::new();
        for id in self.instances.lock().unwrap().keys() {
            ids.push(id.clone());
        }
        for id in ids {
            self.leave_size_of(&id, client);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenOptions, PtyManager};

    #[test]
    fn the_newest_ask_sets_the_size_and_its_client_leaving_gives_it_back() {
        let mut wishes = SizeWishes::default();
        wishes.ask(1, (40, 167));
        wishes.ask(2, (30, 102));
        assert_eq!(wishes.leave(2), Some((40, 167)), "the phone went: the desktop's size again");
        assert_eq!(wishes.leave(1), None, "nobody left to draw for");
    }

    #[test]
    fn a_client_leaving_that_was_not_in_use_changes_nothing() {
        let mut wishes = SizeWishes::default();
        wishes.ask(1, (40, 167));
        wishes.ask(2, (30, 102));
        wishes.ask(1, (40, 167));
        assert_eq!(wishes.leave(2), None, "the desktop took it back already");
        assert_eq!(wishes.leave(9), None, "one that never asked");
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_goes_back_to_the_size_of_the_client_still_showing_it() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-sizes".into()), command: Some(vec!["sleep".into(), "30".into()]), rows: 24, cols: 80, ..OpenOptions::default() };
        manager.open(opts).unwrap();
        let (desktop, phone) = (size_client(), size_client());
        manager.resize_for("pty-sizes", desktop, 40, 167).unwrap();
        manager.resize_for("pty-sizes", phone, 30, 102).unwrap();
        assert_eq!(manager.size("pty-sizes"), Some((30, 102)));
        manager.leave_size(phone);
        assert_eq!(manager.size("pty-sizes"), Some((40, 167)));
        let _ = manager.close("pty-sizes");
    }
}
