//! The list of reviews on disk, so a daemon that restarts still knows what
//! it was reviewing: those that were running come back interrupted, ready to
//! be launched again, instead of vanishing.

use std::path::{Path, PathBuf};

use super::registry::Saved;

fn path() -> Option<PathBuf> {
    Some(bento_core::home_dir()?.join(".bento").join("review-runs.json"))
}

pub(super) fn load() -> Vec<Saved> {
    path().map(|path| load_from(&path)).unwrap_or_default()
}

pub(super) fn save(saved: &[Saved]) {
    if let Some(path) = path() {
        let _ = save_to(&path, saved);
    }
}

fn load_from(path: &Path) -> Vec<Saved> {
    let Ok(raw) = std::fs::read_to_string(path) else { return Vec::new() };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Written beside and renamed over: a daemon killed mid-write must not
/// leave half a list that reads as none.
fn save_to(path: &Path, saved: &[Saved]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let raw = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    let beside = path.with_extension("json.tmp");
    std::fs::write(&beside, raw).map_err(|e| e.to_string())?;
    std::fs::rename(&beside, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::registry::{Registry, Spec};
    use super::*;

    #[test]
    fn the_list_written_is_the_list_read_back() {
        let dir = std::env::temp_dir().join(format!("bento-review-runs-{}", std::process::id()));
        let path = dir.join("review-runs.json");
        let mut registry = Registry::default();
        let spec = Spec { cwd: "/r".into(), base: "main".into(), branch: Some("feat/a".into()), context: Some("ojo".into()), agents: "claude".into(), in_terminal: false };
        registry.start(spec, "1".into(), 1);

        save_to(&path, &registry.saved()).unwrap();

        assert_eq!(load_from(&path), registry.saved());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_file_or_a_broken_one_is_an_empty_list() {
        let dir = std::env::temp_dir().join(format!("bento-review-runs-broken-{}", std::process::id()));
        let path = dir.join("review-runs.json");
        assert!(load_from(&path).is_empty());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{ medio").unwrap();
        assert!(load_from(&path).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
