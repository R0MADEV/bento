//! A project's own settings: the base its tasks are counted against, the key
//! its Docker stacks are named with, and where its devcontainer lives. They
//! lived in the desktop's localStorage, so the phone counted ↑↓ against
//! another base and `bento docker prepare` needed them typed in by hand.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettings {
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub project_key: Option<String>,
    #[serde(default)]
    pub devcontainer_dir: Option<String>,
}

/// The settings saved for the repo `folder` is in, a task of it included;
/// none saved reads as empty.
pub fn load(folder: &str) -> ProjectSettings {
    let Some(dir) = crate::store::store_dir("projects") else { return ProjectSettings::default() };
    load_in(&dir, &key_of(&dir, folder))
}

pub fn save(folder: &str, settings: &ProjectSettings) -> Result<(), String> {
    let dir = crate::store::store_dir("projects").ok_or("no home dir")?;
    save_in(&dir, &key_of(&dir, folder), settings)
}

/// Which project a folder's settings are filed under: its project
/// (`store::project_identity`), so every task of it, every client and every
/// clone of it, wherever it is, finds the same ones. Those still filed by the
/// repo's folder, as they were, are moved over.
pub(crate) fn key_of(dir: &Path, folder: &str) -> String {
    let repo = main_folder(folder).unwrap_or_else(|| folder.trim_end_matches('/').to_string());
    let key = crate::store::project_identity(&repo);
    crate::store::moved_in(dir, &key, &repo, "json");
    key
}

fn load_in(dir: &Path, repo: &str) -> ProjectSettings {
    let Ok(raw) = std::fs::read_to_string(path_in(dir, repo)) else { return ProjectSettings::default() };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_in(dir: &Path, repo: &str, settings: &ProjectSettings) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    std::fs::write(path_in(dir, repo), raw).map_err(|e| e.to_string())
}

/// The file of `repo`: the same project with or without a trailing slash.
pub(crate) fn path_in(dir: &Path, repo: &str) -> std::path::PathBuf {
    dir.join(format!("{}.json", crate::store::fnv1a(repo.trim_end_matches('/'))))
}

/// The repo's own folder for any folder of it, a task's included: where
/// its settings are kept.
pub fn main_folder(path: &str) -> Option<String> {
    let is_folder = Path::new(path).is_dir();
    if !is_folder {
        return None;
    }
    let common = crate::vcs::git_cmd(path, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
    let common = Path::new(common.trim());
    let top = common.parent()?.canonicalize().ok()?;
    Some(top.to_string_lossy().into_owned())
}

/// The base a task list is counted against: the one asked for, else the
/// one saved for the project; none lets the task's upstream count.
pub fn base_with(asked: Option<&str>, saved: &ProjectSettings) -> Option<String> {
    let asked = asked.filter(|base| !base.is_empty());
    asked.map(str::to_string).or_else(|| saved.base.clone())
}

/// The key its Docker stacks are named with: the one saved, else the
/// repo folder's name.
pub fn project_key(repo: &str, settings: &ProjectSettings) -> String {
    let saved = settings.project_key.as_deref().map(str::trim).filter(|key| !key.is_empty());
    if let Some(key) = saved {
        return key.to_string();
    }
    let folder = repo.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    folder.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-project-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn what_is_saved_for_a_project_reads_back_and_others_keep_theirs() {
        let dir = dir("roundtrip");
        let settings = ProjectSettings { base: Some("origin/develop".into()), project_key: Some("deitu".into()), devcontainer_dir: None };
        save_in(&dir, "/code/deitu/", &settings).unwrap();
        assert_eq!(load_in(&dir, "/code/deitu"), settings, "a trailing slash is the same project");
        assert_eq!(load_in(&dir, "/code/other"), ProjectSettings::default());
    }

    #[test]
    fn a_broken_file_reads_as_nothing_saved() {
        let dir = dir("broken");
        save_in(&dir, "/code/x", &ProjectSettings::default()).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap() {
            std::fs::write(entry.unwrap().path(), "{not json").unwrap();
        }
        assert_eq!(load_in(&dir, "/code/x"), ProjectSettings::default());
    }

    #[test]
    fn a_task_s_settings_are_its_repo_s() {
        let repo = repo("settings-task");
        commit_file(&repo.0, "root\n", "root");
        let task = repo.0.parent().unwrap().join(format!("{}-task", repo.0.file_name().unwrap().to_string_lossy()));
        run(&repo.0, &["worktree", "add", "-qb", "feat/x", task.to_str().unwrap()]);
        let main = repo.0.canonicalize().unwrap().to_string_lossy().into_owned();

        assert_eq!(main_folder(task.to_str().unwrap()).as_deref(), Some(main.as_str()));
        assert_eq!(main_folder(&main).as_deref(), Some(main.as_str()));
        assert_eq!(main_folder("/no/such/folder"), None);
        let _ = std::fs::remove_dir_all(task);
    }

    #[test]
    fn a_task_list_counts_against_the_asked_base_else_the_saved_one() {
        let saved = ProjectSettings { base: Some("origin/develop".into()), ..ProjectSettings::default() };
        assert_eq!(base_with(Some("main"), &saved).as_deref(), Some("main"));
        assert_eq!(base_with(Some(""), &saved).as_deref(), Some("origin/develop"), "the phone asks with none");
        assert_eq!(base_with(None, &saved).as_deref(), Some("origin/develop"));
        assert_eq!(base_with(None, &ProjectSettings::default()), None);
    }

    #[test]
    fn the_stack_key_is_the_saved_one_else_the_folder_name() {
        let saved = ProjectSettings { project_key: Some("custom".into()), ..ProjectSettings::default() };
        assert_eq!(project_key("/code/deitu/", &saved), "custom");
        assert_eq!(project_key("/code/deitu/", &ProjectSettings::default()), "deitu");
    }

    #[test]
    fn a_project_s_settings_follow_it_to_another_clone_and_old_ones_are_moved_over() {
        let first = repo("settings-first");
        commit_file(&first.0, "root\n", "root");
        run(&first.0, &["remote", "add", "origin", "git@github.com:irontec/isbc.git"]);
        let second = repo("settings-second");
        commit_file(&second.0, "root\n", "root");
        run(&second.0, &["remote", "add", "origin", "https://github.com/irontec/isbc.git"]);
        let dir = dir("clones");
        let main = main_folder(first.0.to_str().unwrap()).unwrap();
        let saved = ProjectSettings { base: Some("origin/develop".into()), ..ProjectSettings::default() };
        save_in(&dir, &main, &saved).unwrap();

        let key = key_of(&dir, second.0.to_str().unwrap());
        assert_eq!(key, "github.com/irontec/isbc");
        assert_eq!(load_in(&dir, &key), ProjectSettings::default(), "nothing moved until the first clone asks");
        assert_eq!(load_in(&dir, &key_of(&dir, first.0.to_str().unwrap())), saved);
        assert_eq!(load_in(&dir, &key_of(&dir, second.0.to_str().unwrap())), saved, "the other clone reads them too");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
