//! The devcontainer commands. All the logic (recipes, JSON patching,
//! isolation and port discovery) lives in `bento_docker::devcontainer`.

pub use bento_docker::devcontainer::*;

use bento_docker::devcontainer::recipe::{create_recipe_dir, run_recipe_git};
use bento_docker::isolate::IsolateResult;
use bento_docker::port_probe::ServiceUrl;

#[tauri::command]
pub async fn devcontainer_recipe_preview(
    worktree_path: String,
    recipes_dir: Option<String>,
    project_key: String,
) -> Result<RecipePreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        bento_review::devcontainer_env::preview(&worktree_path, recipes_dir.as_deref(), Some(&project_key))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn devcontainer_recipe_create(
    recipes_dir: String,
    project_key: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || create_recipe_dir(&recipes_dir, &project_key))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn devcontainer_recipe_git(
    recipes_dir: String,
    action: String,
    message: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_recipe_git(&recipes_dir, &action, message.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn devcontainer_isolate(
    worktree_path: String,
    recipes_dir: Option<String>,
    project_key: String,
    devcontainer_dir: Option<String>,
    allow_tracked: Option<bool>,
) -> Result<IsolateResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        bento_review::devcontainer_env::isolate(
            &worktree_path,
            recipes_dir.as_deref(),
            Some(&project_key),
            devcontainer_dir,
            allow_tracked.unwrap_or(false),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Starts the worktree's prepared devcontainer with the tool VS Code's
/// extension carries (`bento_docker::devcontainer::launch`), isolated and
/// with no file of the project touched; VS Code then attaches to it.
#[tauri::command]
pub async fn devcontainer_up(worktree_path: String) -> Result<bento_docker::devcontainer::launch::Started, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::devcontainer::launch::up(&worktree_path))
        .await
        .map_err(|error| error.to_string())?
}

/// The services of the worktree's devcontainer that do not run its plan now
/// (`bento_docker::devcontainer::applied`): ▶ makes them anew.
#[tauri::command]
pub async fn devcontainer_pending(worktree_path: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || bento_docker::devcontainer::applied::pending(&worktree_path))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn devcontainer_recipe_status(
    worktree_path: String,
    devcontainer_dir: Option<String>,
) -> Result<Option<RecipeApplyResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        bento_docker::devcontainer::isolate::devcontainer_recipe_status(
            &worktree_path,
            devcontainer_dir,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn devcontainer_urls(
    worktree_path: String,
    devcontainer_dir: Option<String>,
) -> Result<Vec<ServiceUrl>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        bento_review::devcontainer_env::urls(&worktree_path, devcontainer_dir)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The worktree's prepared devcontainer, none when it has none
/// (`bento_review::devcontainer_env::prepared`): which environment it shows.
#[tauri::command]
pub async fn devcontainer_prepared(
    worktree_path: String,
    devcontainer_dir: Option<String>,
) -> Result<Option<bento_review::devcontainer_env::PreparedDevcontainer>, String> {
    tauri::async_runtime::spawn_blocking(move || bento_review::devcontainer_env::prepared(&worktree_path, devcontainer_dir))
        .await
        .map_err(|error| error.to_string())
}

/// The key the project's stacks are named with: saved, else its folder's.
#[tauri::command]
pub fn project_key_of(repo: String) -> String {
    bento_review::devcontainer_env::project_key_of(&repo)
}
