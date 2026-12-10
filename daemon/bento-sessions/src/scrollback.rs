//! What the agents leave written: each panel's scrollback and the chat
//! history. They go to files under ~/.config/bento/ and not to localStorage, which has
//! 5-10 MB for everything and this alone would fill it.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) fn config_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no home dir".to_string())?;
    let dir = PathBuf::from(home).join(".config").join("bento");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

fn history_dir() -> Result<PathBuf, String> {
    let dir = config_dir()?.join("agent-history");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

/// A readable, collision-free file name for a scope. The scope
/// may carry slashes or colons (worktree paths), so it's turned into
/// ASCII and a stable hash is appended (`DefaultHasher` uses fixed keys) so
/// two different scopes don't end up in the same file.
fn scope_filename(scope: &str) -> String {
    let mut hasher = DefaultHasher::new();
    scope.hash(&mut hasher);
    let hash = hasher.finish();
    let mut safe = String::with_capacity(scope.len());
    for c in scope.chars() {
        let is_kept = c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
        if !is_kept {
            safe.push('_');
            continue;
        }
        safe.push(c);
    }
    let start = safe.len().saturating_sub(48); // safe is ASCII → the index lands on a char boundary
    format!("{}-{hash:016x}.json", &safe[start..])
}

pub fn history_load(scope: &str) -> Result<String, String> {
    load(&history_dir()?.join(scope_filename(scope)), &[])
}

pub fn history_save(scope: &str, content: &str) -> Result<(), String> {
    check_json(content, "agent history")?;
    save(&history_dir()?.join(scope_filename(scope)), content, false)
}

pub fn history_clear(scope: &str) -> Result<(), String> {
    let _ = fs::remove_file(history_dir()?.join(scope_filename(scope)));
    Ok(())
}

fn chat_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join("chat-history.json"))
}

pub fn chat_load() -> Result<String, String> {
    let path = chat_path()?;
    let backup = path.with_extension("json.bak");
    load(&path, &[backup])
}

pub fn chat_save(content: &str) -> Result<(), String> {
    check_json(content, "chat history")?;
    save(&chat_path()?, content, true)
}

/// A malformed payload is rejected before touching the disk.
fn check_json(content: &str, what: &str) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(content)
        .map(|_| ())
        .map_err(|error| format!("invalid {what}: {error}"))
}

/// Whatever is there, or `[]`: a broken file must not keep the panel from starting.
fn load(path: &Path, fallbacks: &[PathBuf]) -> Result<String, String> {
    let mut candidates: Vec<&Path> = vec![path];
    for fallback in fallbacks {
        candidates.push(fallback.as_path());
    }
    for candidate in candidates {
        let Ok(content) = fs::read_to_string(candidate) else { continue };
        if serde_json::from_str::<serde_json::Value>(&content).is_err() {
            continue;
        }
        return Ok(content);
    }
    Ok("[]".to_string())
}

/// Atomic write: temp file and rename, so a crash halfway doesn't leave
/// the history corrupt. With `keep_backup` the previous copy is kept too,
/// which is what `chat_load` falls back to if the good one breaks.
pub(crate) fn save(path: &Path, content: &str, keep_backup: bool) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let mut file = fs::File::create(&temporary).map_err(|error| error.to_string())?;
    file.write_all(content.as_bytes()).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    if keep_backup && path.exists() {
        fs::copy(path, path.with_extension("json.bak")).map_err(|error| error.to_string())?;
    }
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("bento-{name}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_scope_always_maps_to_the_same_safe_filename() {
        let scope = "bento.agents.wt:/Users/x/Desktop/konect-nixon";
        let name = scope_filename(scope);
        assert_eq!(name, scope_filename(scope), "tiene que ser estable");
        assert!(name.ends_with(".json"));
        assert!(!name.contains('/') && !name.contains(':'), "nada de separadores");
        assert_ne!(scope_filename("bento.agents"), scope_filename("bento.agents.wt:/a/b"));
    }

    #[test]
    fn saving_and_loading_a_history_round_trips() {
        let dir = temp_dir("scrollback-roundtrip");
        let path = dir.join("h.json");
        save(&path, r#"["scrollback-a","scrollback-b"]"#, false).unwrap();
        assert_eq!(load(&path, &[]).unwrap(), r#"["scrollback-a","scrollback-b"]"#);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_or_corrupt_file_loads_empty() {
        let dir = temp_dir("scrollback-corrupt");
        let path = dir.join("h.json");
        assert_eq!(load(&path, &[]).unwrap(), "[]");
        fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path, &[]).unwrap(), "[]");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_chat_history_falls_back_to_the_last_good_backup() {
        let dir = temp_dir("scrollback-backup");
        let path = dir.join("chat-history.json");
        save(&path, r#"[{"role":"user","content":"first"}]"#, true).unwrap();
        save(&path, r#"[{"role":"user","content":"second"}]"#, true).unwrap();
        fs::write(&path, "broken").unwrap();
        let loaded = load(&path, &[path.with_extension("json.bak")]).unwrap();
        assert!(loaded.contains("first"), "{loaded}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_content_never_reaches_disk() {
        assert!(check_json("not json", "agent history").is_err());
        assert!(check_json(r#"{"ok":true}"#, "agent history").is_ok());
    }
}
