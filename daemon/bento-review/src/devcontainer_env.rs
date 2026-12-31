//! A worktree's devcontainer as every client asks for it: what the request
//! leaves out (the project's key, which `.devcontainer`) is what its project
//! saved (`project_settings`), checked once here, so the desktop, the CLI
//! and the phone prepare it alike.

use bento_docker::devcontainer::isolate::{devcontainer_urls, isolate_devcontainer};
use bento_docker::devcontainer::recipe::checked_recipe_preview;
use bento_docker::devcontainer::RecipePreview;
use bento_docker::isolate::IsolateResult;
use bento_docker::port_probe::ServiceUrl;

use crate::project_settings::{self, ProjectSettings};

/// `(project key, devcontainer folder)`: those asked, else those saved for
/// the project of `repo`; refused when the key is not one.
pub fn choice_with(
    repo: &str,
    saved: &ProjectSettings,
    asked_key: Option<&str>,
    asked_dir: Option<String>,
) -> Result<(String, Option<String>), String> {
    let key = match asked_key.map(str::trim) {
        Some(asked) if !asked.is_empty() => asked.to_string(),
        _ => project_settings::project_key(repo, saved),
    };
    if !bento_docker::compose_yaml::valid_project_key(&key) {
        return Err(INVALID_KEY.into());
    }
    Ok((key, asked_dir.or_else(|| saved.devcontainer_dir.clone())))
}

const INVALID_KEY: &str = "invalid project key";

fn choice(worktree: &str, asked_key: Option<&str>, asked_dir: Option<String>) -> Result<(String, Option<String>), String> {
    let repo = project_settings::main_folder(worktree).unwrap_or_default();
    choice_with(&repo, &project_settings::load(worktree), asked_key, asked_dir)
}

/// Prepares the worktree's devcontainer (`isolate_devcontainer`).
pub fn isolate(
    worktree: &str,
    recipes_dir: Option<&str>,
    asked_key: Option<&str>,
    asked_dir: Option<String>,
    allow_tracked: bool,
) -> Result<IsolateResult, String> {
    let (key, dir) = choice(worktree, asked_key, asked_dir)?;
    isolate_devcontainer(worktree, recipes_dir, &key, dir, allow_tracked)
}

/// The pages of the worktree's prepared devcontainer.
pub fn urls(worktree: &str, asked_dir: Option<String>) -> Result<Vec<ServiceUrl>, String> {
    let dir = asked_dir.or(project_settings::load(worktree).devcontainer_dir);
    devcontainer_urls(worktree, dir)
}

/// What applying the project's recipe would do to the worktree.
pub fn preview(worktree: &str, recipes_dir: Option<&str>, asked_key: Option<&str>) -> Result<RecipePreview, String> {
    let (key, _) = choice(worktree, asked_key, None)?;
    checked_recipe_preview(recipes_dir, &key, worktree)
}

/// A prepared devcontainer as its worktree shows it: its pages and the
/// recipe applied to it.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct PreparedDevcontainer {
    pub urls: Vec<ServiceUrl>,
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recipe: Option<bento_docker::devcontainer::RecipeApplyResult>,
}

/// The worktree's prepared devcontainer; none when it has none (a compose
/// project, a plain folder): what decides which environment it shows.
pub fn prepared(worktree: &str, asked_dir: Option<String>) -> Option<PreparedDevcontainer> {
    let dir = asked_dir.or(project_settings::load(worktree).devcontainer_dir);
    let urls = devcontainer_urls(worktree, dir.clone()).ok()?;
    let recipe = bento_docker::devcontainer::isolate::devcontainer_recipe_status(worktree, dir).ok().flatten();
    Some(PreparedDevcontainer { urls, recipe })
}

/// The key the project's stacks are named with: saved, else its folder's.
pub fn project_key_of(repo: &str) -> String {
    project_settings::project_key(repo, &project_settings::load(repo))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(key: Option<&str>, dir: Option<&str>) -> ProjectSettings {
        ProjectSettings { project_key: key.map(str::to_string), devcontainer_dir: dir.map(str::to_string), ..ProjectSettings::default() }
    }

    #[test]
    fn what_is_not_asked_is_what_the_project_saved_else_its_folder() {
        let project = saved(Some("nixon"), Some(".devcontainer"));
        assert_eq!(choice_with("/r/konect-nixon", &project, None, None), Ok(("nixon".to_string(), Some(".devcontainer".to_string()))));
        assert_eq!(choice_with("/r/konect-nixon", &saved(None, None), Some(""), None), Ok(("konect-nixon".to_string(), None)));
    }

    #[test]
    fn a_folder_without_a_prepared_devcontainer_has_none() {
        let dir = std::env::temp_dir().join(format!("bento-devcontainer-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".devcontainer")).unwrap();
        std::fs::write(dir.join(".devcontainer/devcontainer.json"), "{}").unwrap();
        let path = dir.to_str().unwrap();
        assert!(prepared(path, None).is_none());
        std::fs::write(dir.join(".devcontainer/.env"), "BENTO_HOST_3000=20110\n").unwrap();
        let shown = prepared(path, Some(".devcontainer".into())).expect("its ports are known");
        assert_eq!(shown.urls[0].url, "http://localhost:20110");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_asked_wins_and_an_odd_key_is_refused() {
        let project = saved(Some("nixon"), Some(".devcontainer"));
        assert_eq!(choice_with("/r/x", &project, Some("other"), Some("tools/.devcontainer".into())), Ok(("other".to_string(), Some("tools/.devcontainer".to_string()))));
        assert_eq!(choice_with("/r/x", &project, Some("../escape"), None), Err("invalid project key".to_string()));
    }
}
