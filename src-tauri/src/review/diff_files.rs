//! A diff already cut into its files, as the panels draw it. The diff used to
//! come to the webview whole and go back to Rust to be cut: twice over IPC
//! for what can be hundreds of kilobytes. A hash of it tells a refresh whether
//! anything changed without the text making the trip.

use bento_review::changes::PatchFile;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DiffFiles {
    /// Changes when the diff changes, and only then.
    pub hash: String,
    pub files: Vec<PatchFile>,
}

pub fn diff_files(raw: &str) -> DiffFiles {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    raw.hash(&mut hasher);
    let hash = format!("{:016x}-{}", hasher.finish(), raw.len());
    DiffFiles { hash, files: bento_review::changes::patch_files(raw) }
}

/// Everything uncommitted, new files included, as the Review panel lists it.
#[tauri::command]
pub async fn git_diff_files(path: String) -> Result<DiffFiles, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::status::worktree_diff(&path).map(|raw| diff_files(&raw)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn git_ref_diff_files(path: String, base: String, target: String) -> Result<DiffFiles, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::log::ref_diff(&path, &base, &target).map(|raw| diff_files(&raw)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn git_review_worktree_diff_files(path: String, base: String) -> Result<DiffFiles, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::status::review_worktree_diff(&path, &base).map(|raw| diff_files(&raw)))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-old\n+new\n";

    #[test]
    fn a_diff_comes_cut_into_its_files() {
        let files = diff_files(PATCH).files;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].file, "a.ts");
    }

    #[test]
    fn the_hash_changes_with_the_diff_and_only_then() {
        assert_eq!(diff_files(PATCH).hash, diff_files(PATCH).hash);
        assert_ne!(diff_files(PATCH).hash, diff_files(&PATCH.replace("new", "newer")).hash);
        assert_ne!(diff_files(PATCH).hash, diff_files("").hash);
    }

    #[test]
    fn an_empty_diff_has_no_files() {
        assert!(diff_files("").files.is_empty());
    }
}
