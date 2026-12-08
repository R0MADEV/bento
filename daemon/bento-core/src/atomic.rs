//! Writing a small file under `~/.bento` whole: to a sibling first, then
//! renamed over the old one, so a reader never sees half of it. Every store
//! there (the shared projects, a client's last pick) writes this way.

use std::path::Path;

pub fn write(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, path).map_err(|e| e.to_string())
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
        assert!(!path.with_extension("json.partial").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
