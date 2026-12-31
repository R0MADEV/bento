//! The stack a worktree is planned from, as Docker resolves it
//! (`compose_config`): the worktree's project compose and what main
//! publishes, each as the planner's one shape, and what the worktree must
//! hold apart from main. Without Docker to ask, the compose text is planned
//! as it is written.

use std::path::Path;

use crate::compose_config::{self, StateIsolation};
use crate::environment::override_of;

pub(crate) struct ResolvedStack {
    /// The worktree's project compose, canonical.
    pub base: Option<String>,
    /// Everything main publishes (its compose and its overrides), canonical.
    pub main: Option<String>,
    pub state: StateIsolation,
    /// Main's compose project, as Docker names it.
    pub main_project: Option<String>,
    /// `(service, variables)` of each service, as Docker resolved them.
    pub environments: Vec<(String, Vec<(String, String)>)>,
    /// The stack's own proxy, when it runs one (`stack_proxy`).
    pub own_proxy: Option<crate::stack_proxy::OwnProxy>,
}

/// The stack of the worktree at `worktree` whose compose is `compose` (its
/// text `base`) and whose own file is `own`, beside the main checkout at
/// `main`. A compose an earlier Bento rewrote on disk is not the text planned
/// from (git's is): then only that text is read.
pub(crate) fn resolved_stack(worktree: &str, main: Option<&Path>, compose: &str, own: &str, base: &str) -> ResolvedStack {
    let on_disk = std::fs::read_to_string(Path::new(worktree).join(compose)).unwrap_or_default();
    if on_disk != base {
        return ResolvedStack { base: None, main: None, state: StateIsolation::default(), main_project: None, environments: Vec::new(), own_proxy: None };
    }
    // The project's compose alone: Bento's own file is the plan, not its input.
    let resolved = compose_config::resolve(Path::new(worktree), &[compose]);
    let project = bento_core::worktree_names::compose_project(worktree);
    let state = match &resolved {
        Some(stack) => compose_config::state_isolation(stack, &project),
        None => StateIsolation::default(),
    };
    let base = resolved.as_ref().map(compose_config::canonical);
    let main_resolved = main.and_then(|main| main_stack(main, compose, own));
    let main_project = main_resolved.as_ref().map(|stack| stack.project.clone());
    let main = main_resolved.as_ref().map(compose_config::canonical);
    let mut environments = Vec::new();
    let services: &[compose_config::ResolvedService] = match &resolved {
        Some(stack) => &stack.services,
        None => &[],
    };
    for service in services {
        environments.push((service.name.clone(), service.environment.clone()));
    }
    let own_proxy = match &resolved {
        Some(stack) => crate::stack_proxy::own_proxy(stack, &project),
        None => None,
    };
    ResolvedStack { base, main, state, main_project, environments, own_proxy }
}

/// Gives the worktree its images from main's before its stack starts
/// (`compose_config::seed_images`): its own, so main's are never rebuilt
/// over, and none rebuilt only to start it.
pub(crate) fn seed_worktree_images(worktree: &str, compose: &str) {
    let Some(resolved) = compose_config::resolve(Path::new(worktree), &[compose]) else { return };
    let project = bento_core::worktree_names::compose_project(worktree);
    compose_config::seed_images(&compose_config::state_isolation(&resolved, &project).seeds);
}

// What main publishes: its compose with the overrides beside it, as it runs.
fn main_stack(main: &Path, compose: &str, own: &str) -> Option<compose_config::Resolved> {
    let project_override = override_of(compose);
    let mut files = vec![compose];
    for extra in [project_override.as_str(), own] {
        if files.contains(&extra) || !main.join(extra).is_file() {
            continue;
        }
        files.push(extra);
    }
    compose_config::resolve(main, &files)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    fn git(dir: &std::path::Path, args: &[&str]) {
        assert!(Command::new("git").args(args).current_dir(dir).status().unwrap().success(), "git {args:?}");
    }

    /// Four-space indent and long port syntax: the text reader found no
    /// service and the worktree got no environment.
    #[test]
    fn any_compose_docker_accepts_is_planned() {
        if crate::docker_bin().is_none() {
            return; // Docker resolves the stack; without it there is nothing to ask.
        }
        let root = crate::test_support::temporary_directory("resolved-any");
        crate::test_support::init_test_git_repo(&root);
        let compose = "services:\n    web:\n        image: nginx\n        ports:\n            - target: 80\n              published: 8080\n        volumes:\n            - data:/data\nvolumes:\n    data:\n        name: shared-data\n";
        std::fs::write(root.join("compose.yaml"), compose).unwrap();
        git(&root, &["add", "-f", "compose.yaml"]);
        git(&root, &["commit", "-qm", "base"]);
        let linked = root.with_file_name(format!("{}.worktrees", root.file_name().unwrap().to_string_lossy())).join("feat-x");
        git(&root, &["worktree", "add", "-q", "-b", "feat/x", linked.to_str().unwrap()]);

        let path = linked.to_str().unwrap();
        crate::isolate::isolate(path).unwrap();

        let own = std::fs::read_to_string(crate::stack_files::stack_file(path).unwrap()).unwrap();
        assert!(own.contains("  web:\n"), "{own}");
        assert!(own.contains("ports: !override\n      - \"127.0.0.1:"), "{own}");
        assert!(!own.contains(":8080:80"), "main's host port is main's: {own}");
        let project = bento_core::worktree_names::compose_project(path);
        assert!(own.contains(&format!("  data:\n    name: {project}_data\n")), "{own}");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(linked.parent().unwrap());
        let _ = std::fs::remove_dir_all(root);
    }
}
