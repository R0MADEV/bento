//! Terminal profiles: what each one is called and which shell it opens with.
//!
//! They lived only in the desktop's browser, so from the phone there was no
//! way to open a terminal with your shell. Here they sit in `~/.bento`, next
//! to everything else the three clients share. The appearance fields
//! (theme, font size) travel with the profile but are only looked at by whoever
//! paints with them: the TUI inherits those of the terminal hosting it.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub shell: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
}

fn profiles_path() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".bento").join("terminal-profiles.json"))
}

/// The profiles in a file. An unreadable or corrupt one is "there are none": the
/// cost of getting it wrong is opening with the default shell.
///
/// The path is a parameter so a test doesn't have to move `HOME`, which is
/// global and makes tests race each other.
pub fn list_in(path: &std::path::Path) -> Vec<Profile> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<Profile>>(&raw).ok())
        .unwrap_or_default()
}

/// Replaces the whole list, which is how whoever edits it edits it.
pub fn save_in(path: &std::path::Path, profiles: &[Profile]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let raw = serde_json::to_string(profiles).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

pub fn list() -> Vec<Profile> {
    profiles_path().map(|path| list_in(&path)).unwrap_or_default()
}

pub fn save(profiles: &[Profile]) -> Result<(), String> {
    let path = profiles_path().ok_or_else(|| "no home dir".to_string())?;
    save_in(&path, profiles)
}

/// A profile's shell. The client sending the id and not the shell is what
/// prevents asking over HTTP to run anything at all.
pub fn shell_of(id: &str) -> Option<String> {
    list()
        .into_iter()
        .find(|profile| profile.id == id)
        .map(|profile| profile.shell)
        .filter(|shell| !shell.is_empty())
}
