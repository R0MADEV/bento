//! The row last picked on the Docker and Notes tabs (and Review's project), kept in `~/.bento` so a
//! new `bento` opens on it, as switching tabs already did within one run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".bento").join("tui-selected.json"))
}

fn read_in(path: &Path) -> BTreeMap<String, String> {
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

/// The key picked last on `tab`, if any was.
pub(in crate::tui::panels) fn picked_in(path: &Path, tab: &str) -> Option<String> {
    read_in(path).remove(tab)
}

/// Keeps `key` as `tab`'s pick, the other tabs' as they were, written whole.
pub(in crate::tui::panels) fn pick_in(path: &Path, tab: &str, key: &str) -> Result<(), String> {
    let mut picked = read_in(path);
    if picked.get(tab).map(String::as_str) == Some(key) {
        return Ok(());
    }
    picked.insert(tab.to_string(), key.to_string());
    bento_core::atomic::write(path, &serde_json::to_string(&picked).map_err(|e| e.to_string())?)
}

pub(in crate::tui) fn picked(tab: &str) -> Option<String> {
    picked_in(&file()?, tab)
}

/// Best effort: a pick not kept only means the next run opens on the first.
pub(in crate::tui) fn pick(tab: &str, key: &str) {
    if let Some(path) = file() {
        let _ = pick_in(&path, tab, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-remembered-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("tui-selected.json")
    }

    #[test]
    fn nothing_is_picked_before_anything_was() {
        assert_eq!(picked_in(&scratch("none"), "docker"), None);
    }

    #[test]
    fn each_tab_keeps_its_own_last_pick() {
        let path = scratch("tabs");
        pick_in(&path, "docker", "relaykit-synapse").unwrap();
        pick_in(&path, "notes", "ideas.md").unwrap();
        pick_in(&path, "docker", "aps-db").unwrap();
        assert_eq!(picked_in(&path, "docker").as_deref(), Some("aps-db"));
        assert_eq!(picked_in(&path, "notes").as_deref(), Some("ideas.md"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_broken_file_is_read_as_nothing_picked() {
        let path = scratch("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(picked_in(&path, "docker"), None);
        pick_in(&path, "docker", "aps-db").unwrap();
        assert_eq!(picked_in(&path, "docker").as_deref(), Some("aps-db"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
