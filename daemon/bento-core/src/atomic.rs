//! Writing a small file under `~/.bento` whole: to a sibling first, then
//! renamed over the old one, so a reader never sees half of it. Every store
//! there (the shared projects, a client's last pick) writes this way. The
//! desktop, the CLI and the daemon are separate processes writing the same
//! files, so each write has a sibling of its own, and a change made from what
//! is on disk ([`update`]) waits for any other one to finish.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn write(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = partial_of(path);
    std::fs::write(&partial, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, path).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        e.to_string()
    })
}

/// Rewrites `path` from what it holds now (empty when there is no file yet),
/// with every other process's change kept: they take turns on a lock file.
pub fn update(path: &Path, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let current = std::fs::read_to_string(path).unwrap_or_default();
    write(path, &change(&current)?)
}

/// A sibling no other writer, in this process or another, picks too.
fn partial_of(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{n}.partial", std::process::id()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_lands_whole_with_its_folder_made_and_no_partial_left() {
        let dir = std::env::temp_dir().join(format!("bento-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("store.json");
        super::write(&path, "[1]").unwrap();
        super::write(&path, "[2]").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[2]");
        let leftovers = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "only the file, no partial copy");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-atomic-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The desktop, the CLI and the daemon write the same files: one writer's
    /// half-written copy must never be what another renames into place.
    #[test]
    fn writers_at_the_same_time_never_share_a_partial_file() {
        let dir = scratch("race");
        let path = dir.join("store.json");
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let path = path.clone();
                std::thread::spawn(move || (0..40).map(|_| super::write(&path, &format!("[{n}]"))).collect::<Result<Vec<_>, _>>())
            })
            .collect();
        for writer in writers {
            writer.join().unwrap().expect("every write lands");
        }
        let kept: Vec<u32> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(kept.len(), 1);
        let leftovers = std::fs::read_dir(&dir).unwrap().filter(|entry| entry.as_ref().unwrap().path() != path).count();
        assert_eq!(leftovers, 0, "no partial copies left behind");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A change made from what is on disk keeps every other writer's change.
    #[test]
    fn changes_from_writers_at_the_same_time_are_all_kept() {
        let dir = scratch("update");
        let path = dir.join("store.json");
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let path = path.clone();
                std::thread::spawn(move || {
                    super::update(&path, |raw| {
                        let mut seen: Vec<u32> = serde_json::from_str(raw).unwrap_or_default();
                        seen.push(n);
                        serde_json::to_string(&seen).map_err(|e| e.to_string())
                    })
                })
            })
            .collect();
        for writer in writers {
            let landed: Result<(), String> = writer.join().unwrap();
            landed.expect("every change lands");
        }
        let mut kept: Vec<u32> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        kept.sort();
        assert_eq!(kept, (0..8).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(dir);
    }
}
