use crate::*;
use crate::compose_yaml::*;

pub mod recipe;
pub mod json_patch;
pub mod env_ports;
pub mod isolate;
pub mod compose_file;
pub mod vscode_cli;
pub mod prepare;
pub mod launch;
pub mod applied;
pub mod watched;


#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct RecipeFilePreview {
    pub path: String,
    pub action: RecipeAction,
    pub tracked: bool,
}

/// What applying a recipe does to one of its files in the worktree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "kebab-case")]
pub enum RecipeAction {
    Create,
    Unchanged,
    Overwrite,
    OverwriteTracked,
}

impl RecipeAction {
    /// Whether it replaces a file the worktree has.
    pub fn overwrites(self) -> bool {
        matches!(self, RecipeAction::Overwrite | RecipeAction::OverwriteTracked)
    }
}

/// What a recipe preview warns about, for each client to word its own way.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RecipeWarning {
    /// The worktree has more than one devcontainer: one must be chosen.
    MultipleDevcontainers,
    /// The recipe's compose override has no `services:`.
    InvalidComposeOverride { path: String },
    /// The recipe's post-create script cannot run.
    PostcreateNotExecutable { path: String },
    /// Anything else, as the core said it.
    Other { message: String },
}

#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct RecipePreview {
    pub project_key: String,
    pub recipe_dir: Option<String>,
    pub recipe_exists: bool,
    pub devcontainer_dirs: Vec<String>,
    pub files: Vec<RecipeFilePreview>,
    pub warnings: Vec<RecipeWarning>,
    /// How many files applying it overwrites, and how many of them git tracks:
    /// what applying it asks to confirm.
    pub overwrites: usize,
    pub tracked_overwrites: usize,
}

/// `(overwrites, tracked overwrites)` of a recipe's files.
pub fn overwrites_of(files: &[RecipeFilePreview]) -> (usize, usize) {
    let mut overwrites = 0;
    let mut tracked = 0;
    for file in files {
        if !file.action.overwrites() {
            continue;
        }
        overwrites += 1;
        if file.tracked {
            tracked += 1;
        }
    }
    (overwrites, tracked)
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct RecipeApplyResult {
    pub project_key: String,
    pub recipe_dir: String,
    pub devcontainer_dir: String,
    pub applied: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    /// Seconds since the epoch: JSON carries it as a number.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub applied_at: u64,
}

const GIT_FOLDER: &str = ".git";
const DEVCONTAINER_FOLDER: &str = ".devcontainer";
const DEVCONTAINER_FILE: &str = "devcontainer.json";

// The `.devcontainer` folder (from `root`) of a `devcontainer.json`; none
// for any other file.
fn devcontainer_folder(file: &Path, root: &Path) -> Option<PathBuf> {
    if file.file_name()? != DEVCONTAINER_FILE {
        return None;
    }
    let folder = file.parent()?;
    if folder.file_name()? != DEVCONTAINER_FOLDER {
        return None;
    }
    Some(folder.strip_prefix(root).ok()?.to_path_buf())
}

/// Finds every `.devcontainer` containing a `devcontainer.json`, ordered by depth
/// and then lexically. Paths are relative to the worktree.
pub fn find_devcontainer_dirs(worktree: &str) -> Vec<String> {
    let root = Path::new(worktree);
    let mut pending = vec![root.to_path_buf()];
    let mut found = Vec::<PathBuf>::new();
    while let Some(directory) = pending.pop() {
        let Ok(read_dir) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut entries = Vec::new();
        for entry in read_dir.flatten() {
            entries.push(entry);
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries.into_iter().rev() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            // A folder with a `.git` of its own (a submodule, a nested
            // repository) is another project, its devcontainers its own.
            let is_own_folder = file_type.is_dir() && entry.file_name() != GIT_FOLDER;
            if is_own_folder && !entry.path().join(GIT_FOLDER).exists() {
                pending.push(entry.path());
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let Some(folder) = devcontainer_folder(&entry.path(), root) else { continue };
            found.push(folder);
        }
    }
    found.sort_by(|left, right| {
        left.components()
            .count()
            .cmp(&right.components().count())
            .then_with(|| left.cmp(right))
    });
    let mut relative = Vec::new();
    for path in &found {
        relative.push(relative_path_string(path));
    }
    relative
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn find_devcontainer_dir(worktree: &str) -> Option<String> {
    find_devcontainer_dirs(worktree).into_iter().next()
}

/// Marks a file as `--skip-worktree` in the worktree's git index so local edits
/// (our compose rewrite) never show up in status or land in the branch.
pub fn skip_worktree(worktree_path: &str, file: &str) {
    let git = login_shell_output("command -v git")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "git".into());
    let _ = Command::new(&git)
        .args(["update-index", "--skip-worktree", file])
        .current_dir(worktree_path)
        .output();
}

#[cfg(test)]
mod tests {
    use super::*;
    
    use crate::test_support::*;

    #[test]
    fn finds_root_devcontainer_directory() {
        let worktree = temporary_directory("find-root");
        let directory = worktree.join(".devcontainer");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("devcontainer.json"), "{}").unwrap();
        assert_eq!(
            find_devcontainer_dir(worktree.to_str().unwrap()).as_deref(),
            Some(".devcontainer")
        );
        let _ = std::fs::remove_dir_all(worktree);
    }

    /// ZetesisPortal: its submodule `payload-agents` (another project) has a
    /// `.devcontainer` of its own; the project's is the only one to choose.
    #[test]
    fn a_devcontainer_inside_a_submodule_or_nested_repository_is_not_the_project_s() {
        let worktree = temporary_directory("find-submodule");
        for directory in [".devcontainer", "payload-agents/.devcontainer", "vendor/lib/.devcontainer"] {
            std::fs::create_dir_all(worktree.join(directory)).unwrap();
            std::fs::write(worktree.join(directory).join("devcontainer.json"), "{}").unwrap();
        }
        std::fs::write(worktree.join("payload-agents/.git"), "gitdir: ../.git/modules/payload-agents\n").unwrap();
        std::fs::create_dir_all(worktree.join("vendor/lib/.git")).unwrap();
        assert_eq!(find_devcontainer_dirs(worktree.to_str().unwrap()), [".devcontainer"]);
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn finds_nested_devcontainer_directory() {
        let worktree = temporary_directory("find-nested");
        let directory = worktree.join("apps/foo/.devcontainer");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("devcontainer.json"), "{}").unwrap();
        assert_eq!(
            find_devcontainer_dir(worktree.to_str().unwrap()).as_deref(),
            Some("apps/foo/.devcontainer")
        );
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn finds_all_devcontainers_in_stable_order() {
        let worktree = temporary_directory("find-multiple");
        for relative in ["apps/web/.devcontainer", ".devcontainer", "apps/api/.devcontainer"] {
            let directory = worktree.join(relative);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("devcontainer.json"), "{}").unwrap();
        }
        assert_eq!(find_devcontainer_dirs(worktree.to_str().unwrap()), vec![
            ".devcontainer", "apps/api/.devcontainer", "apps/web/.devcontainer",
        ]);
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn recipe_pipeline_is_idempotent_for_nested_devcontainer() {
        let root = temporary_directory("pipeline");
        let worktree = root.join("worktree");
        let recipes = root.join("recipes");
        let devcontainer = worktree.join("apps/api/.devcontainer");
        init_test_git_repo(&worktree);
        std::fs::create_dir_all(&devcontainer).unwrap();
        std::fs::write(devcontainer.join("devcontainer.json"), r#"{
  "dockerComposeFile": "docker-compose.yml",
  "postCreateCommand": "bash setup.sh"
}"#).unwrap();
        std::fs::write(devcontainer.join("docker-compose.yml"), SAMPLE_NO_SUBNET).unwrap();
        let recipe_devcontainer = recipes.join("project/apps/api/.devcontainer");
        std::fs::create_dir_all(&recipe_devcontainer).unwrap();
        std::fs::write(recipe_devcontainer.join("docker-compose.override.yml"), "services:\n  web:\n    environment:\n      LOCAL: 1\n").unwrap();
        std::fs::write(recipe_devcontainer.join("bento-postcreate.sh"), "#!/bin/sh\ntrue\n").unwrap();

        let mut first = recipe::overlay_recipe_detailed(recipes.to_str().unwrap(), "project", worktree.to_str().unwrap(), false);
        first.devcontainer_dir = "apps/api/.devcontainer".into();
        assert!(json_patch::wire_recipe_into_devcontainer(worktree.to_str().unwrap(), &first.devcontainer_dir, &first.applied).is_empty());
        env_ports::write_bento_env(worktree.to_str().unwrap(), &first.devcontainer_dir, &[(3000, 20200)]);
        recipe::write_recipe_state(worktree.to_str().unwrap(), &first.devcontainer_dir, &first);

        let json = std::fs::read_to_string(devcontainer.join("devcontainer.json")).unwrap();
        assert!(json.contains("docker-compose.override.yml"), "{json}");
        assert!(json.contains("bash apps/api/.devcontainer/bento-postcreate.sh"), "{json}");
        assert_eq!(recipe::read_recipe_state(worktree.to_str().unwrap(), &first.devcontainer_dir).unwrap().project_key, "project");

        let second = recipe::overlay_recipe_detailed(recipes.to_str().unwrap(), "project", worktree.to_str().unwrap(), false);
        assert!(second.applied.is_empty());
        assert_eq!(second.skipped.len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    fn file(action: RecipeAction, tracked: bool) -> RecipeFilePreview {
        RecipeFilePreview { path: "x".into(), action, tracked }
    }

    /// What the apply button asks to confirm: overwritten files, tracked ones apart.
    #[test]
    fn a_recipe_counts_what_applying_it_overwrites() {
        let files = [file(RecipeAction::Create, false), file(RecipeAction::Unchanged, true), file(RecipeAction::Overwrite, false), file(RecipeAction::OverwriteTracked, true)];
        assert_eq!(overwrites_of(&files), (2, 1));
        assert_eq!(overwrites_of(&[]), (0, 0));
    }
}
