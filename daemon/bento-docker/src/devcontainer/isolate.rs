//! The orchestration of "prepare an isolated devcontainer": pick the
//! `.devcontainer`, rewrite its compose, apply the project recipe and
//! publish the ports. No UI: used by the desktop, the daemon and the CLI.

use crate::*;
use crate::isolate::{committed, isolate_stack, IsolateResult, StackFiles};
use crate::port_probe::{pairs_to_urls, ServiceUrl};
use super::json_patch::wire_recipe_into_devcontainer;
use super::recipe::{
    overlay_recipe_detailed, read_recipe_state, recipe_files,
    write_recipe_state,
};
use super::{find_devcontainer_dirs, RecipeApplyResult};
use super::compose_file::{compose_files_of, devcontainer_compose, from_root};
use super::prepare::{give_back_config, plan_pairs, write_config};

/// Bento's own compose file for a devcontainer worktree, added to its
/// `dockerComposeFile`: the project's compose is never rewritten.
pub const BENTO_OVERRIDE: &str = "docker-compose.bento.yml";

// The override a project (or its recipe) keeps beside a devcontainer's compose.
const PROJECT_OVERRIDE: &str = "docker-compose.override.yml";

/// Picks the `.devcontainer` to operate on. Without an explicit selection it only
/// works when there is exactly one: preparing the wrong one rewrites files.
pub fn resolve_devcontainer_dir(
    worktree_path: &str,
    requested: Option<String>,
) -> Result<String, String> {
    let candidates = find_devcontainer_dirs(worktree_path);
    match requested {
        Some(selected) if candidates.contains(&selected) => Ok(selected),
        Some(_) => Err("invalid-devcontainer".into()),
        None if candidates.len() == 1 => Ok(candidates[0].clone()),
        None if candidates.is_empty() => Err(crate::errors::DockerError::NoDevcontainer.into()),
        None => Err("multiple-devcontainers".into()),
    }
}

/// Leaves the worktree ready for VS Code's "Reopen in Container" with an isolated
/// stack, then copies the project's optional recipe on top. The
/// devcontainer can be at any depth; without a recipes directory the generic
/// compose isolation is done anyway.
pub fn isolate_devcontainer(
    worktree_path: &str,
    recipes_dir: Option<&str>,
    project_key: &str,
    devcontainer_dir: Option<String>,
    allow_tracked: bool,
) -> Result<IsolateResult, String> {
    if !crate::isolate::is_linked_worktree(worktree_path) {
        return Err(crate::errors::DockerError::MainCheckout.into());
    }
    let candidates = find_devcontainer_dirs(worktree_path);
    if candidates.is_empty() {
        return Err(crate::errors::DockerError::NoDevcontainer.into());
    }
    let devcontainer_dir = resolve_devcontainer_dir(worktree_path, devcontainer_dir)?;
    let directory = Path::new(worktree_path).join(&devcontainer_dir);
    // What an earlier Bento changed in the project's devcontainer.json is
    // given back first: nothing of the project is Bento's.
    give_back_config(worktree_path, &devcontainer_dir);
    let json = std::fs::read_to_string(directory.join("devcontainer.json")).unwrap_or_default();
    let listed = compose_files_of(&json, BENTO_OVERRIDE);
    let Some(compose_relative) = devcontainer_compose(worktree_path, &devcontainer_dir, &listed) else {
        // An image's or a Dockerfile's: one container VS Code starts and
        // forwards ports for itself, with no stack to keep apart.
        let stack = bento_core::worktree_names::stack_name(worktree_path);
        return Ok(IsolateResult { stack, subnet: String::new(), urls: Vec::new(), shared_host: Vec::new(), recipe: None });
    };
    let compose_path = Path::new(worktree_path).join(&compose_relative);

    let worktree_dir = bento_core::worktree_names::stack_name(worktree_path);

    // The recipe first: its files (an override adding services, say) are part
    // of the stack the worktree is planned from.
    let mut recipe = None;
    if let Some(directory) = recipes_dir {
        recipe = (!directory.trim().is_empty()).then(|| overlay_recipe_detailed(directory, project_key, worktree_path, allow_tracked));
    }
    let wiring_errors = wire_recipe_into_devcontainer(
        worktree_path,
        &devcontainer_dir,
        &recipe_files_present(worktree_path, recipes_dir, project_key),
    );

    let content = std::fs::read_to_string(&compose_path).map_err(|error| error.to_string())?;
    // An earlier Bento rewrote the project's compose itself: plan from the
    // project's own text and keep the ports that one gave.
    let rewritten = already_isolated(&content, &worktree_dir);
    let base = if rewritten { committed(worktree_path, &compose_relative).unwrap_or_else(|| content.clone()) } else { content.clone() };
    // The plan an earlier Bento wrote in the worktree keeps its ports.
    let legacy_own = format!("{devcontainer_dir}/{BENTO_OVERRIDE}");
    let legacy_plan = std::fs::read_to_string(Path::new(worktree_path).join(&legacy_own)).ok();
    let earlier = match (rewritten, &legacy_plan) {
        (true, _) => content.clone(),
        (false, Some(text)) => text.clone(),
        (false, None) => String::new(),
    };
    let directory = Path::new(worktree_path).join(&devcontainer_dir);
    // The other files `dockerComposeFile` lists, and the override a project
    // keeps beside its compose: their services and ports are the stack's.
    let mut layers = Vec::new();
    let mut layer_files = Vec::new();
    for file in listed.get(1..).unwrap_or_default() {
        let Some(relative) = from_root(&devcontainer_dir, file) else { continue };
        layer_files.push(relative);
    }
    let beside = format!("{devcontainer_dir}/{PROJECT_OVERRIDE}");
    if !layer_files.contains(&beside) {
        layer_files.push(beside);
    }
    let mut config_files = vec![compose_relative.clone()];
    for relative in &layer_files {
        let Ok(layer) = std::fs::read_to_string(Path::new(worktree_path).join(relative)) else { continue };
        layers.push(layer);
        config_files.push(relative.clone());
    }
    let known = super::env_ports::known_ports(&std::fs::read_to_string(directory.join(".env")).unwrap_or_default());
    let plan_file = crate::stack_files::devcontainer_plan(worktree_path).ok_or("no home folder for Bento's plans")?;
    let files = StackFiles { base: &base, compose: &compose_relative, own: &legacy_own, plan: &plan_file, earlier: &earlier, layers: &layers, known: &known };
    let plan = isolate_stack(worktree_path, &files)?;
    if legacy_plan.is_some() {
        let _ = std::fs::remove_file(Path::new(worktree_path).join(&legacy_own));
    }
    write_config(worktree_path, &devcontainer_dir, &config_files, &plan_file)?;
    let result_subnet = crate::isolate::subnets_text(&plan);
    let pairs = plan_pairs(&crate::stack_files::devcontainer_plan_text(worktree_path).unwrap_or_default());
    if let Some(result) = recipe.as_mut() {
        result.devcontainer_dir = devcontainer_dir.clone();
        result.errors.extend(wiring_errors);
        write_recipe_state(worktree_path, &devcontainer_dir, result);
    }

    Ok(IsolateResult {
        stack: worktree_dir.clone(),
        shared_host: plan.state.host_network.clone(),
        subnet: result_subnet,
        urls: pairs_to_urls(&pairs),
        recipe,
    })
}

/// The state of the last recipe applied over a devcontainer of the worktree.
pub fn devcontainer_recipe_status(
    worktree_path: &str,
    devcontainer_dir: Option<String>,
) -> Result<Option<RecipeApplyResult>, String> {
    let selected = resolve_devcontainer_dir(worktree_path, devcontainer_dir)?;
    Ok(read_recipe_state(worktree_path, &selected))
}

/// Reads the port map from `.devcontainer/.env` (written by
/// `isolate_devcontainer`) and returns browsable URLs. Cheap and
/// read-only: used to show the URLs of an already prepared task again.
pub fn devcontainer_urls(
    worktree_path: &str,
    devcontainer_dir: Option<String>,
) -> Result<Vec<ServiceUrl>, String> {
    let candidates = find_devcontainer_dirs(worktree_path);
    let devcontainer_dir = match devcontainer_dir {
        Some(path) if candidates.contains(&path) => path,
        Some(_) => return Err("invalid-devcontainer".into()),
        None => {
            let Some(first) = candidates.into_iter().next() else {
                return Err(crate::errors::DockerError::NoDevcontainer.into());
            };
            first
        }
    };
    // The plan in Bento's folder; a worktree an earlier Bento prepared kept
    // its ports in `.devcontainer/.env`.
    let planned = crate::stack_files::devcontainer_plan_text(worktree_path);
    if let Some(plan) = planned {
        let pairs = plan_pairs(&plan);
        if !pairs.is_empty() {
            return Ok(pairs_to_urls(&pairs));
        }
    }
    let env_path = Path::new(worktree_path).join(devcontainer_dir).join(".env");
    let content =
        std::fs::read_to_string(&env_path).map_err(|_| String::from(crate::errors::DockerError::NoDevcontainer))?;
    let pairs = super::env_ports::known_ports(&content);
    if pairs.is_empty() {
        return Err(crate::errors::DockerError::NoDevcontainer.into());
    }
    Ok(pairs_to_urls(&pairs))
}

fn already_isolated(content: &str, worktree_dir: &str) -> bool {
    let target = format!("name: {worktree_dir}");
    content
        .lines()
        .any(|line| line.starts_with("name:") && line.trim_end() == target)
}

/// The recipe files that are actually copied into the worktree.
fn recipe_files_present(
    worktree_path: &str,
    recipes_dir: Option<&str>,
    project_key: &str,
) -> Vec<String> {
    let Some(directory) = recipes_dir else {
        return Vec::new();
    };
    let mut present = Vec::new();
    for (source, relative) in recipe_files(directory, project_key).unwrap_or_default() {
        let is_copied = std::fs::read(&source).ok() == std::fs::read(Path::new(worktree_path).join(&relative)).ok();
        if is_copied {
            present.push(relative);
        }
    }
    present
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn commit_all(worktree: &Path) {
        for args in [vec!["add", "-A"], vec!["commit", "-q", "-m", "base"]] {
            assert!(Command::new("git").args(args).current_dir(worktree).status().unwrap().success());
        }
    }

    fn devcontainer_fixture(name: &str, relative: &str) -> PathBuf {
        let worktree = temporary_directory(name);
        let directory = worktree.join(relative);
        init_linked_worktree(&worktree);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("devcontainer.json"), "{\n  \"dockerComposeFile\": \"docker-compose.yml\"\n}").unwrap();
        std::fs::write(directory.join("docker-compose.yml"), SAMPLE_NO_SUBNET).unwrap();
        worktree
    }

    #[test]
    fn resolving_without_candidates_reports_no_devcontainer() {
        let worktree = temporary_directory("resolve-empty");
        std::fs::create_dir_all(&worktree).unwrap();
        assert_eq!(
            resolve_devcontainer_dir(worktree.to_str().unwrap(), None),
            Err(crate::errors::DockerError::NoDevcontainer.into())
        );
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn resolving_several_candidates_needs_an_explicit_choice() {
        let worktree = devcontainer_fixture("resolve-many", "apps/api/.devcontainer");
        let second = worktree.join("apps/web/.devcontainer");
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("devcontainer.json"), "{}").unwrap();
        let path = worktree.to_str().unwrap();
        assert_eq!(resolve_devcontainer_dir(path, None), Err("multiple-devcontainers".into()));
        assert_eq!(resolve_devcontainer_dir(path, Some("nope".into())), Err("invalid-devcontainer".into()));
        assert_eq!(
            resolve_devcontainer_dir(path, Some("apps/web/.devcontainer".into())).unwrap(),
            "apps/web/.devcontainer"
        );
        let _ = std::fs::remove_dir_all(worktree);
    }

    fn plan_text(path: &str) -> String {
        std::fs::read_to_string(crate::stack_files::devcontainer_plan(path).unwrap()).unwrap()
    }

    fn config_text(path: &str) -> String {
        std::fs::read_to_string(crate::stack_files::devcontainer_config(path).unwrap()).unwrap()
    }

    fn absolute(path: &Path) -> String {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().to_string()
    }

    #[test]
    fn the_main_checkout_s_devcontainer_is_never_planned() {
        let worktree = temporary_directory("dc-main-never");
        init_test_git_repo(&worktree);
        std::fs::create_dir_all(worktree.join(".devcontainer")).unwrap();
        std::fs::write(worktree.join(".devcontainer/devcontainer.json"), "{\n  \"dockerComposeFile\": \"docker-compose.yml\"\n}").unwrap();
        std::fs::write(worktree.join(".devcontainer/docker-compose.yml"), SAMPLE_NO_SUBNET).unwrap();
        let path = worktree.to_str().unwrap();
        let error = isolate_devcontainer(path, None, "project", None, false).unwrap_err();
        assert_eq!(error, String::from(crate::errors::DockerError::MainCheckout));
        assert!(!crate::stack_files::devcontainer_plan(path).unwrap().exists());
        let _ = std::fs::remove_dir_all(worktree);
    }

    /// Preparing a worktree's devcontainer touches no file of the project:
    /// the plan and the `devcontainer.json` Bento starts it from are its own.
    #[test]
    fn preparing_a_devcontainer_leaves_every_project_file_as_it_was() {
        let worktree = devcontainer_fixture("isolate-own", "apps/api/.devcontainer");
        let path = worktree.to_str().unwrap();
        let directory = worktree.join("apps/api/.devcontainer");
        let json_before = std::fs::read_to_string(directory.join("devcontainer.json")).unwrap();

        let first = isolate_devcontainer(path, None, "project", None, false).unwrap();

        assert_eq!(std::fs::read_to_string(directory.join("docker-compose.yml")).unwrap(), SAMPLE_NO_SUBNET);
        assert_eq!(std::fs::read_to_string(directory.join("devcontainer.json")).unwrap(), json_before);
        assert!(!directory.join(BENTO_OVERRIDE).exists());
        assert!(!directory.join(".env").exists());
        let stack = bento_core::worktree_names::stack_name(path);
        let plan = plan_text(path);
        assert!(plan.contains(&format!("container_name: {stack}-web")), "{plan}");
        assert!(plan.contains("ports: !override\n      - \"127.0.0.1:"), "{plan}");
        let config = config_text(path);
        let compose = absolute(&directory.join("docker-compose.yml"));
        let plan_path = crate::stack_files::devcontainer_plan(path).unwrap().to_string_lossy().to_string();
        assert!(config.contains(&serde_json::to_string(&compose).unwrap()), "{config}");
        assert!(config.contains(&serde_json::to_string(&plan_path).unwrap()), "{config}");
        assert_eq!(first.urls.len(), 1);
        assert_eq!(devcontainer_urls(path, None).unwrap(), first.urls);
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn a_recipe_service_is_published_on_the_loopback_and_bentos_plan_goes_last() {
        let worktree = devcontainer_fixture("isolate-recipe", ".devcontainer");
        let recipes = temporary_directory("isolate-recipe-recipes");
        let recipe = recipes.join("project/.devcontainer");
        std::fs::create_dir_all(&recipe).unwrap();
        std::fs::write(
            recipe.join("docker-compose.override.yml"),
            "services:\n  keycloak:\n    image: keycloak\n    ports:\n      - \"${BENTO_HOST_8080:-8080}:8080\"\n",
        )
        .unwrap();
        let path = worktree.to_str().unwrap();
        let result = isolate_devcontainer(path, Some(recipes.to_str().unwrap()), "project", None, false).unwrap();

        let stack = bento_core::worktree_names::stack_name(path);
        let plan = plan_text(path);
        assert!(plan.contains(&format!("  keycloak:\n    container_name: {stack}-keycloak\n    ports: !override\n      - \"127.0.0.1:")), "{plan}");
        let mut keycloak_host = None;
        for url in &result.urls {
            if url.service == "port 8080" {
                keycloak_host = url.url.rsplit(':').next().map(String::from);
            }
        }
        let host = keycloak_host.expect("keycloak's page");
        assert!(plan.contains(&format!("127.0.0.1:{host}:8080")), "{plan}");
        let config = config_text(path);
        let order = [absolute(&worktree.join(".devcontainer/docker-compose.yml")), absolute(&worktree.join(".devcontainer/docker-compose.override.yml"))];
        let first = config.find(&serde_json::to_string(&order[0]).unwrap()).expect("the compose");
        let second = config.find(&serde_json::to_string(&order[1]).unwrap()).expect("the recipe's override");
        assert!(first < second, "{config}");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(worktree);
        let _ = std::fs::remove_dir_all(recipes);
    }

    #[test]
    fn a_devcontainer_naming_its_compose_compose_yaml_is_isolated_too() {
        let worktree = temporary_directory("isolate-compose-yaml");
        let directory = worktree.join(".devcontainer");
        init_linked_worktree(&worktree);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("devcontainer.json"), "{\n  \"dockerComposeFile\": \"compose.yaml\"\n}").unwrap();
        std::fs::write(directory.join("compose.yaml"), SAMPLE_NO_SUBNET).unwrap();
        let path = worktree.to_str().unwrap();
        let result = isolate_devcontainer(path, None, "project", None, false).unwrap();
        assert_eq!(result.urls.len(), 1);
        let compose = absolute(&directory.join("compose.yaml"));
        assert!(config_text(path).contains(&serde_json::to_string(&compose).unwrap()));
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn isolating_again_keeps_the_same_plan_and_ports() {
        let worktree = devcontainer_fixture("isolate-twice", ".devcontainer");
        let path = worktree.to_str().unwrap();
        let first = isolate_devcontainer(path, None, "project", None, false).unwrap();
        let plan = plan_text(path);
        let second = isolate_devcontainer(path, None, "project", None, false).unwrap();
        assert_eq!(second.urls, first.urls);
        assert_eq!(plan_text(path), plan);
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(worktree);
    }

    /// An earlier Bento wired its file into the worktree's devcontainer.json
    /// (hidden with skip-worktree) and wrote its plan there: the project's
    /// file is given back as committed, the plan moves out with its ports.
    #[test]
    fn what_an_earlier_bento_changed_in_the_devcontainer_is_given_back() {
        let worktree = devcontainer_fixture("isolate-undo", ".devcontainer");
        commit_all(&worktree);
        let directory = worktree.join(".devcontainer");
        let committed = std::fs::read_to_string(directory.join("devcontainer.json")).unwrap();
        std::fs::write(directory.join("devcontainer.json"), format!("{{\n  \"dockerComposeFile\": [\"docker-compose.yml\", \"{BENTO_OVERRIDE}\"]\n}}")).unwrap();
        let legacy = "services:\n  web:\n    container_name: x-web\n    ports: !override\n      - \"127.0.0.1:23999:3000\"\n    environment:\n      BENTO_SERVICE_WEB: \"web\"\n";
        std::fs::write(directory.join(BENTO_OVERRIDE), legacy).unwrap();
        let path = worktree.to_str().unwrap();

        let result = isolate_devcontainer(path, None, "project", None, false).unwrap();

        assert_eq!(std::fs::read_to_string(directory.join("devcontainer.json")).unwrap(), committed);
        assert!(!directory.join(BENTO_OVERRIDE).exists());
        assert_eq!(result.urls[0].url, "http://localhost:23999");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn a_worktree_bento_prepared_before_keeps_its_ports() {
        let worktree = devcontainer_fixture("isolate-before", ".devcontainer");
        let compose = worktree.join(".devcontainer/docker-compose.yml");
        commit_all(&worktree);
        // How the earlier Bento left it: the project's own compose rewritten.
        let worktree_dir = worktree.file_name().unwrap().to_str().unwrap().to_string();
        let rewritten = format!("name: {worktree_dir}\nservices:\n  web:\n    image: nginx\n    container_name: {worktree_dir}-web\n    ports:\n      - \"23456:3000\"\n");
        std::fs::write(&compose, rewritten).unwrap();
        let result = isolate_devcontainer(worktree.to_str().unwrap(), None, "project", None, false).unwrap();
        assert_eq!(result.urls[0].url, "http://localhost:23456");
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn urls_without_a_prepared_environment_report_no_devcontainer() {
        let worktree = devcontainer_fixture("urls-missing", ".devcontainer");
        assert_eq!(
            devcontainer_urls(worktree.to_str().unwrap(), None),
            Err(crate::errors::DockerError::NoDevcontainer.into())
        );
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn recipe_status_is_empty_until_a_recipe_is_applied() {
        let worktree = devcontainer_fixture("status-empty", ".devcontainer");
        assert!(devcontainer_recipe_status(worktree.to_str().unwrap(), None).unwrap().is_none());
        let _ = std::fs::remove_dir_all(worktree);
    }
}
