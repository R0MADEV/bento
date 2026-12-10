//! The folders inside a folder, as every client browses them: the CLI's
//! review and add-project pickers and the phone's folder picker.

use std::path::Path;

/// The names of the folders right inside `dir`, A to Z whatever their case;
/// hidden ones only when `include_hidden`. None when it cannot be read.
pub fn subfolders(dir: &Path, include_hidden: bool) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_hidden = name.starts_with('.');
        if is_hidden && !include_hidden {
            continue;
        }
        names.push(name);
    }
    names.sort_by_key(|name| name.to_lowercase());
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_s_folders_come_a_to_z_and_hidden_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("bento-subfolders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for name in ["Beta", "alpha", ".git"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        std::fs::write(dir.join("file.txt"), "").unwrap();

        assert_eq!(subfolders(&dir, false), ["alpha", "Beta"]);
        assert_eq!(subfolders(&dir, true), [".git", "alpha", "Beta"]);
        assert!(subfolders(&dir.join("missing"), false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
