//! Which browser data store is whose: a worktree's tabs keep their cookies,
//! storage and cache in a store of their own, named from its path, and the
//! stores of worktrees gone from disk are removed. What every client that
//! embeds a browser decides alike; the platform's store is its own.

/// Where WebView2 and WebKitGTK keep each store, under the app's data folder.
pub const SESSIONS_FOLDER: &str = "web-sessions";

// Every worktree runs its app on localhost, and cookies ignore the port: in one
// shared store, logging in on one branch would log out the others. A worktree's
// tab gets a store of its own, named from its path so it survives restarts.
pub fn session_store(key: &str) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    let mut hash = crate::fnv::Fnv1a::default();
    for (half, salt) in [(0usize, 0u8), (8, 0x5a)] {
        for b in key.bytes() {
            hash.write_byte(b ^ salt);
        }
        bytes[half..half + 8].copy_from_slice(&hash.finish().to_be_bytes());
    }
    bytes
}

pub fn store_folder(store: &[u8; 16]) -> String {
    let mut folder = String::with_capacity(32);
    for b in store {
        folder.push_str(&format!("{b:02x}"));
    }
    folder
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionRecord {
    pub store: String,
    pub path: String,
}

/// The records with `path`'s store; None when it was already there.
pub fn with_record(records: &[SessionRecord], store: &str, path: &str) -> Option<Vec<SessionRecord>> {
    for record in records {
        if record.store == store {
            return None;
        }
    }
    let mut updated = records.to_vec();
    updated.push(SessionRecord { store: store.to_string(), path: path.to_string() });
    Some(updated)
}

/// The records to keep, and those of worktrees no longer on disk: their
/// stores go, so no cookie or session of a deleted task is left behind.
pub fn orphans(records: &[SessionRecord], exists: impl Fn(&str) -> bool) -> (Vec<SessionRecord>, Vec<SessionRecord>) {
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for record in records {
        if exists(&record.path) {
            kept.push(record.clone());
        } else {
            gone.push(record.clone());
        }
    }
    (kept, gone)
}

/// The records as stored; unreadable ones are none (no store is removed).
pub fn parse_records(text: &str) -> Vec<SessionRecord> {
    serde_json::from_str(text).unwrap_or_default()
}

/// A recorded store's identifier (`web_panel::store_folder` reversed).
pub fn store_bytes(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

pub fn records_text(records: &[SessionRecord]) -> String {
    serde_json::to_string_pretty(records).unwrap_or_else(|_| "[]".into())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn record(store: &str, path: &str) -> SessionRecord {
        SessionRecord { store: store.into(), path: path.into() }
    }

    #[test]
    fn a_worktrees_store_is_recorded_once() {
        let first = with_record(&[], "aa", "/w/a").unwrap();
        assert_eq!(first, vec![record("aa", "/w/a")]);
        assert_eq!(with_record(&first, "aa", "/w/a"), None);
    }

    #[test]
    fn the_stores_of_worktrees_no_longer_on_disk_are_the_ones_to_remove() {
        let records = vec![record("aa", "/w/a"), record("bb", "/w/gone"), record("cc", "/w/c")];
        let (kept, gone) = orphans(&records, |path| path != "/w/gone");
        assert_eq!(kept, vec![record("aa", "/w/a"), record("cc", "/w/c")]);
        assert_eq!(gone, vec![record("bb", "/w/gone")]);
    }

    #[test]
    fn the_records_read_back_what_was_written() {
        let records = vec![record("aa", "/w/a"), record("bb", "/w/b")];
        assert_eq!(parse_records(&records_text(&records)), records);
    }

    #[test]
    fn a_recorded_store_turns_back_into_its_identifier() {
        let store = session_store("/w/a");
        let hex = store_folder(&store);
        assert_eq!(store_bytes(&hex), Some(store));
        assert_eq!(store_bytes("zz"), None);
    }

    #[test]
    fn unreadable_records_are_none() {
        assert!(parse_records("{oops").is_empty());
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn a_worktree_always_gets_the_same_store() {
        assert_eq!(session_store("/w/a"), session_store("/w/a"));
    }

    #[test]
    fn two_worktrees_get_different_stores() {
        assert_ne!(session_store("/w/a"), session_store("/w/b"));
    }

    #[test]
    fn a_store_names_its_folder_in_hex() {
        let folder = store_folder(&session_store("/w/a"));
        assert_eq!(folder.len(), 32);
        assert!(folder.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
