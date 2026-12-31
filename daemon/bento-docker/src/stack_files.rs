//! Where Bento keeps a worktree's plan: in its own folder (`~/.bento/stacks`),
//! never in the worktree. Creating a worktree's environment touches no file
//! of the project, so there is nothing to hide from git either. Compose is
//! told to load it (`COMPOSE_FILE`), by Bento's runs and the worktree's
//! terminals alike.
//!
//! An earlier Bento wrote the plan into the worktree (the compose override):
//! that file is recognised (`legacy_plan`) so its ports are kept, and taken
//! away once the plan lives here, or compose would load both.

use std::path::{Path, PathBuf};

use crate::environment::{override_of, BENTO_COMPOSE};

/// What every plan Bento writes declares: its services' addresses.
const PLAN_MARK: &str = crate::environment::SERVICE_VAR_PREFIX;
const STACKS_DIR: &str = "stacks";
const PLAN_EXTENSION: &str = "yml";

/// The file of the plan of the worktree at `worktree`: its compose project
/// and its path, so two clones of a repo never share one.
pub fn stack_file(worktree: &str) -> Option<PathBuf> {
    named(worktree, PLAN_EXTENSION)
}

/// The plan of the worktree's devcontainer stack.
pub fn devcontainer_plan(worktree: &str) -> Option<PathBuf> {
    named(worktree, DEVCONTAINER_PLAN)
}

/// The compose plan of the worktree, when it was planned.
pub fn plan_of(worktree: &str) -> Option<String> {
    std::fs::read_to_string(stack_file(worktree)?).ok()
}

/// The devcontainer's plan of the worktree, when it was planned.
pub fn devcontainer_plan_text(worktree: &str) -> Option<String> {
    std::fs::read_to_string(devcontainer_plan(worktree)?).ok()
}

/// Everything the worktree's plans say, its compose plan and its
/// devcontainer's, as one text.
pub fn plan_text(worktree: &str) -> String {
    let mut plan = String::new();
    for file in [stack_file(worktree), devcontainer_plan(worktree)].into_iter().flatten() {
        plan.push_str(&std::fs::read_to_string(file).unwrap_or_default());
    }
    plan
}

/// The `devcontainer.json` Bento starts the worktree's devcontainer from:
/// the project's, its compose files absolute and the plan last.
pub fn devcontainer_config(worktree: &str) -> Option<PathBuf> {
    named(worktree, DEVCONTAINER_CONFIG)
}

const DEVCONTAINER_PLAN: &str = "devcontainer.yml";
const DEVCONTAINER_CONFIG: &str = "devcontainer.json";

fn named(worktree: &str, ending: &str) -> Option<PathBuf> {
    let project = bento_core::worktree_names::compose_project(worktree);
    let spelled = std::fs::canonicalize(worktree).unwrap_or_else(|_| PathBuf::from(worktree));
    let print = bento_core::fnv::fnv1a(spelled.to_string_lossy().as_bytes());
    Some(home()?.join(STACKS_DIR).join(format!("{project}-{print:016x}.{ending}")))
}

/// Bento's plan left in the worktree by an earlier Bento: an untracked
/// override of its compose (or Bento's own name) holding Bento's mark.
pub fn legacy_plan(worktree: &str, compose: &str) -> Option<(PathBuf, String)> {
    for name in names(compose) {
        let file = Path::new(worktree).join(&name);
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let is_bentos = text.contains(PLAN_MARK) && !crate::devcontainer::recipe::git_file_is_tracked(worktree, &name);
        if is_bentos {
            return Some((file, text));
        }
    }
    None
}

/// The worktree is gone: so is its plan.
pub fn forget(worktree: &str) {
    for ending in [PLAN_EXTENSION, DEVCONTAINER_PLAN, DEVCONTAINER_CONFIG] {
        let Some(file) = named(worktree, ending) else { continue };
        let _ = std::fs::remove_file(file);
    }
}

fn names(compose: &str) -> [String; 2] {
    [override_of(compose), BENTO_COMPOSE.to_string()]
}

fn home() -> Option<PathBuf> {
    // Tests never write the user's home.
    if cfg!(test) {
        return Some(std::env::temp_dir().join("bento-stack-files-tests"));
    }
    bento_core::bento_home()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_s_plan_lives_outside_it_named_after_its_stack() {
        let worktree = "/x/aps.worktrees/feat-login";
        let file = stack_file(worktree).unwrap();
        assert!(!file.starts_with(worktree), "{file:?}");
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("aps-feat-login-") && name.ends_with(".yml"), "{name}");
        assert_eq!(stack_file(worktree), Some(file), "the same every time");
        assert_ne!(stack_file("/y/aps.worktrees/feat-login"), stack_file(worktree), "another clone, another plan");
    }

    #[test]
    fn bento_s_plan_left_in_a_worktree_is_recognised_and_a_project_s_file_is_not() {
        let root = crate::test_support::temporary_directory("legacy-plan");
        crate::test_support::init_test_git_repo(&root);
        let path = root.to_str().unwrap();
        std::fs::write(root.join("docker-compose.override.yml"), "services:\n  web:\n    environment:\n      BENTO_SERVICE_WEB: \"web\"\n").unwrap();
        let (file, text) = legacy_plan(path, "docker-compose.yml").unwrap();
        assert_eq!(file, root.join("docker-compose.override.yml"));
        assert!(text.contains(PLAN_MARK));

        std::fs::write(root.join("docker-compose.override.yml"), "services:\n  web:\n    image: mine\n").unwrap();
        assert_eq!(legacy_plan(path, "docker-compose.yml"), None, "the developer's own override");
        let _ = std::fs::remove_dir_all(root);
    }
}
