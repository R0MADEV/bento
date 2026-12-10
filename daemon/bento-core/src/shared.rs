//! What the clients share under `~/.bento`, and noticing that it changed. The
//! desktop, the CLI and the daemon write these files each on its own; the
//! daemon watches them and tells the clients, so none keeps showing an old copy.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

/// Each shared thing, by the name clients are told, and its file in `~/.bento`.
pub const SHARED: [(&str, &str); 3] = [
    ("task-repos", "task-repos.json"),
    ("jira-choice", "jira-choice.json"),
    ("terminal-profiles", "terminal-profiles.json"),
];

/// How each shared file stood when looked at: when it was last written and
/// how long it was; none while it does not exist.
pub type Stamps = BTreeMap<&'static str, Option<(SystemTime, u64)>>;

pub fn stamps_in(dir: &Path) -> Stamps {
    let mut stamps = Stamps::new();
    for (name, file) in SHARED {
        stamps.insert(name, stamp_of(&dir.join(file)));
    }
    stamps
}

/// When the file was last written and how long it is; none when it is not there.
fn stamp_of(file: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(file).ok()?;
    let written = meta.modified().ok()?;
    Some((written, meta.len()))
}

/// The shared files in `~/.bento` as they stand now.
pub fn stamps() -> Stamps {
    let home = std::env::var("HOME").unwrap_or_default();
    stamps_in(&Path::new(&home).join(".bento"))
}

/// The shared things whose file is not as it was.
pub fn changed(before: &Stamps, now: &Stamps) -> Vec<&'static str> {
    let mut changed = Vec::new();
    for (name, stamp) in now {
        let is_as_it_was = before.get(name) == Some(stamp);
        if is_as_it_was {
            continue;
        }
        changed.push(*name);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-shared-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn nothing_written_is_nothing_changed() {
        let dir = scratch("still");
        let before = stamps_in(&dir);
        assert_eq!(changed(&before, &stamps_in(&dir)), Vec::<&str>::new());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Another client adding a project, or making the file for the first time.
    #[test]
    fn a_file_written_or_made_is_its_thing_changed() {
        let dir = scratch("written");
        let before = stamps_in(&dir);
        std::fs::write(dir.join("task-repos.json"), "[\"/r/a\"]").unwrap();
        assert_eq!(changed(&before, &stamps_in(&dir)), vec!["task-repos"]);

        let before = stamps_in(&dir);
        std::fs::write(dir.join("task-repos.json"), "[\"/r/a\",\"/r/b\"]").unwrap();
        std::fs::write(dir.join("jira-choice.json"), "{}").unwrap();
        assert_eq!(changed(&before, &stamps_in(&dir)), vec!["jira-choice", "task-repos"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_removed_is_its_thing_changed() {
        let dir = scratch("removed");
        std::fs::write(dir.join("terminal-profiles.json"), "[]").unwrap();
        let before = stamps_in(&dir);
        std::fs::remove_file(dir.join("terminal-profiles.json")).unwrap();
        assert_eq!(changed(&before, &stamps_in(&dir)), vec!["terminal-profiles"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn other_files_in_the_folder_are_not_watched() {
        let dir = scratch("others");
        let before = stamps_in(&dir);
        std::fs::write(dir.join("agents.json"), "[]").unwrap();
        assert_eq!(changed(&before, &stamps_in(&dir)), Vec::<&str>::new());
        let _ = std::fs::remove_dir_all(dir);
    }
}
