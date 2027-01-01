use std::path::Path;
use std::process::Command;

use crate::cidr::free_after;
use crate::environment::static_networks;
use crate::devcontainer::recipe::git_file_is_tracked;
use crate::environment::{
    compose_env, override_of, own_file, plan_env, project_compose, BENTO_COMPOSE,
};
use crate::environment::{
    claimed_by_others, claimed_subnets, ledger_text, local_port, override_yaml, with_entry, MAIN, parse_ledger, plan_worktree, redirect_moves, with_ports, without_missing,
    Ledger, PlanInput, Subnet, WorktreePlan,
};
use crate::isolate_ports::port_in_use;
use crate::isolate_redirect::redirect_helpers_block;
use crate::pages::page_url;

/// What Bento's routes file for a stack's own proxy ends with, beside its plan.
const ROUTES_EXTENSION: &str = "traefik.yml";
use crate::port_probe::*;
use crate::subnet::*;
use super::devcontainer::RecipeApplyResult;


#[derive(Debug, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct IsolateResult {
    /// The stack's name (`bento_core::worktree_names::stack_name`): its
    /// containers are named after it.
    pub stack: String,
    pub subnet: String,
    pub urls: Vec<ServiceUrl>,
    /// Services on the machine's own network (`network_mode: host`): they
    /// bind the host's ports as main's do, which no plan can move.
    #[serde(rename = "sharedHost")]
    pub shared_host: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recipe: Option<RecipeApplyResult>,
}

/// Writes the task's `docker-compose.override.yml` so its stack runs beside the
/// main repo's and every other worktree's: its own container names, free host
/// ports on this machine only, and, on a stack with static addresses, its own
/// subnet with helpers that lead the main stack's addresses to its own. What
/// each service gets is `environment::plan_worktree`'s to say; this only reads
/// and writes the files.
///
/// Returns the "no-compose" error if the worktree has no compose (under any of
/// Docker's names), which the caller treats as "nothing to isolate here".
pub fn isolate(worktree_path: &str) -> Result<IsolateResult, String> {
    // Main keeps its environment as the project has it: only a worktree is planned.
    if !is_linked_worktree(worktree_path) {
        return Err(crate::errors::DockerError::MainCheckout.into());
    }
    // A worktree made before Bento brought the main checkout's local files
    // and dependencies (`bento_core::local_files`) gets them first.
    bento_core::local_files::bring(worktree_path);
    let Some(compose) = task_compose(worktree_path) else { return Err(crate::errors::DockerError::NoCompose.into()) };
    let base = std::fs::read_to_string(Path::new(worktree_path).join(compose)).map_err(|e| e.to_string())?;
    // A project keeping its own override (in git) keeps it: its services and
    // ports are planned as a layer, and Bento's plan goes beside it.
    let project_override = override_of(compose);
    let keeps_own = git_file_is_tracked(worktree_path, &project_override);
    let own = own_file(keeps_own, compose);
    let mut layers = Vec::new();
    let mut earlier = String::new();
    if keeps_own {
        let working = std::fs::read_to_string(Path::new(worktree_path).join(&project_override)).unwrap_or_default();
        let project = committed(worktree_path, &project_override).unwrap_or_else(|| working.clone());
        // An earlier Bento wrote its plan over the project's: keep its ports.
        let rewritten = working != project;
        earlier = if rewritten { working } else { earlier };
        layers.push(project);
    }
    // The plan lives in Bento's folder, never in the worktree
    // (`stack_files`); one an earlier Bento left in it keeps its ports, then goes.
    let plan_file = crate::stack_files::stack_file(worktree_path).ok_or("no home folder for Bento's plans")?;
    let legacy = crate::stack_files::legacy_plan(worktree_path, compose);
    if let (true, Some((_, text))) = (earlier.is_empty(), &legacy) {
        earlier = text.clone();
    }
    let files = StackFiles { base: &base, compose, own: &own, plan: &plan_file, earlier: &earlier, layers: &layers, known: &[] };
    let plan = isolate_stack(worktree_path, &files)?;
    if let Some((file, _)) = legacy {
        let _ = std::fs::remove_file(file);
    }
    let subnet = subnets_text(&plan);
    let stack = bento_core::worktree_names::stack_name(worktree_path);
    Ok(IsolateResult { stack, subnet, urls: page_urls(&plan), shared_host: plan.state.host_network.clone(), recipe: None })
}

/// A compose stack of a worktree: the project's compose (its text as the
/// project has it) and the file Bento writes beside it, both relative to the
/// worktree.
pub(crate) struct StackFiles<'a> {
    pub base: &'a str,
    pub compose: &'a str,
    /// The name of Bento's file in a worktree, as earlier Bentos (and a
    /// devcontainer, which names it in `devcontainer.json`) wrote it there.
    pub own: &'a str,
    /// Where the plan is written: Bento's folder (`stack_files`), or the
    /// devcontainer's own file.
    pub plan: &'a Path,
    /// What the worktree published before Bento wrote its own file (the
    /// compose an earlier Bento rewrote), so it keeps those ports.
    pub earlier: &'a str,
    /// The project's compose files layered on it (a devcontainer recipe's).
    pub layers: &'a [String],
    /// `(container, host)` ports the worktree had (a devcontainer's `.env`).
    pub known: &'a [(u16, u16)],
}

/// Plans the worktree's stack (`environment::plan_worktree`) and writes it to
/// its own file, with the helpers that lead the main stack's addresses to the
/// worktree's. Any compose: the project's, or a devcontainer's.
pub(crate) fn isolate_stack(worktree_path: &str, files: &StackFiles) -> Result<WorktreePlan, String> {
    let root = Path::new(worktree_path);
    let worktree_dir = bento_core::worktree_names::stack_name(worktree_path);
    let previous = std::fs::read_to_string(files.plan).unwrap_or_else(|_| files.earlier.to_string());
    let main = main_checkout(worktree_path);
    // The main checkout's ports: its own Bento file and the project's override
    // beside its compose (what main publishes, running or not).
    let project_override = override_of(files.compose);
    let main_files = [project_override.as_str()];
    let mut main_override = String::new();
    for file in main_files {
        let Some(main) = main.as_ref() else { continue };
        let Ok(content) = std::fs::read_to_string(main.join(file)) else { continue };
        main_override.push_str(&content);
        main_override.push('\n');
    }
    // The stack as Docker resolves it, when it can say: any compose it
    // accepts is planned alike (`isolate_resolved`).
    let stack = crate::isolate_resolved::resolved_stack(worktree_path, main.as_deref(), files.compose, files.own, files.base);
    let base = stack.base.as_deref().unwrap_or(files.base);
    if let Some(main_stack) = &stack.main {
        main_override = main_stack.clone();
    }
    let siblings = sibling_stacks(worktree_path, main.as_deref(), &[files.own, files.compose]);
    let this = resolved(root).to_string_lossy().into_owned();
    let ledger = without_missing(&read_ledger(), |path| Path::new(path).exists());
    let subnets = worktree_subnets(base, &previous, worktree_path, &claimed_subnets(&ledger, &this))?;
    let claimed = claimed_by_others(&ledger, &this);
    let input = PlanInput {
        worktree_dir: &worktree_dir,
        base,
        main_override: &main_override,
        previous: &previous,
        siblings: &siblings,
        subnets: &subnets,
        layers: files.layers,
        known: files.known,
        claimed: &claimed,
    };
    let mut plan = plan_worktree(&input, port_in_use);
    plan.state = stack.state;
    // Main's names a shared proxy answers, as the worktree's own addresses
    // in its services' environment (`own_names`); none without such a proxy.
    let mut names = crate::own_names::own_names(&crate::host_names_discovery::machine_routes(), &plan, stack.main_project.as_deref().unwrap_or_default());
    // The stack's own proxy routes the worktree's services from Bento's file.
    if let Some(mut proxy) = stack.own_proxy {
        let routes_file = files.plan.with_extension(ROUTES_EXTENSION);
        proxy.routes_file = routes_file.to_string_lossy().into_owned();
        if let Some(folder) = routes_file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        bento_core::atomic::write(&routes_file, &proxy.routes)?;
        names.extend(crate::stack_proxy::own_names_of(&proxy, &plan.services));
        plan.own_proxy = Some(proxy);
    }
    plan.environment = crate::own_names::plan_environment(&stack.environments, &names);
    plan.own_names = crate::own_names::used_names(&names, &stack.environments);
    crate::compose_config::seed_images(&plan.state.seeds);
    if plan.services.is_empty() {
        return Err("no services found".into());
    }

    let mut yaml = override_yaml(&plan, main_git_dir(worktree_path).as_deref());
    // The main stack's addresses written in the project lead to this worktree's,
    // through helpers on Bento's own image, ready before compose needs it.
    let moves = redirect_moves(&plan);
    if !moves.is_empty() {
        let _ = crate::tools_image::ensure();
        yaml.push_str(&redirect_helpers_block(&moves, &worktree_dir));
    }
    if let Some(folder) = files.plan.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    std::fs::write(files.plan, yaml).map_err(|e| e.to_string())?;
    write_ledger(&recorded(&ledger, &this, main.as_deref(), &plan));
    Ok(plan)
}

// The subnet the worktree had for `network`, when it is the size of main's.
fn kept_subnet(had: &[(String, crate::cidr::Cidr)], network: &str, main: &crate::cidr::Cidr) -> Option<crate::cidr::Cidr> {
    for (name, own) in had {
        if name == network && own.len == main.len {
            return Some(*own);
        }
    }
    None
}

/// The port a worktree's own servers use (`environment::local_port`): the
/// same every time, kept in Bento's ledger so no other worktree takes it.
/// None for the main checkout.
pub fn worktree_port(worktree_path: &str) -> Option<u16> {
    // Only a linked worktree (its `.git` is a file pointing at the main
    // repository): the main checkout keeps its own ports, untouched.
    if !is_linked_worktree(worktree_path) {
        return None;
    }
    let this = resolved(Path::new(worktree_path)).to_string_lossy().into_owned();
    let stored = read_ledger();
    let ledger = without_missing(&stored, |path| Path::new(path).exists());
    let (port, updated) = local_port(&ledger, &this, port_in_use);
    if updated != stored {
        write_ledger(&updated);
    }
    port
}

// The ledger with what the worktree now holds (its ports and subnet) and its
// main checkout's subnet, which no other project's worktree may take either.
fn recorded(ledger: &Ledger, this: &str, main: Option<&Path>, plan: &WorktreePlan) -> Ledger {
    if plan.subnets.is_empty() {
        return with_ports(ledger, this, &held_ports(plan));
    }
    let mut owns = Vec::new();
    let mut mains = Vec::new();
    for subnet in &plan.subnets {
        owns.push(subnet.own.to_string());
        mains.push(subnet.main.to_string());
    }
    let updated = with_entry(ledger, this, &held_ports(plan), &owns);
    let Some(main) = main else { return updated };
    let key = format!("{}{MAIN}", resolved(main).to_string_lossy());
    with_entry(&updated, &key, &[], &mains)
}

/// What compose must be told to load a worktree's stack
/// (`environment::compose_env`): nothing unless Bento's plan is beside the
/// project's own override.
pub fn stack_env(worktree_path: &str) -> Vec<(String, String)> {
    let Some(compose) = task_compose(worktree_path) else { return Vec::new() };
    let mut env = files_env(worktree_path, compose);
    // A linked worktree's stack is its own project whatever an `.env` says
    // (one copied from main may name main's); the main checkout is left as
    // the project has it.
    if is_linked_worktree(worktree_path) {
        env.push((COMPOSE_PROJECT_KEY.to_string(), bento_core::worktree_names::compose_project(worktree_path)));
    }
    env
}

const COMPOSE_PROJECT_KEY: &str = crate::environment::PROJECT_NAME_VAR;

// The files compose loads: the project's and Bento's plan kept in its own
// folder; a worktree an earlier Bento planned in place keeps its files.
fn files_env(worktree_path: &str, compose: &str) -> Vec<(String, String)> {
    let root = Path::new(worktree_path);
    // Main never loads a plan of Bento's, even one left for it.
    let plan = crate::stack_files::stack_file(worktree_path).filter(|file| file.is_file() && is_linked_worktree(worktree_path));
    let Some(plan) = plan else {
        let has_own = root.join(BENTO_COMPOSE).exists();
        return compose_env(&own_file(has_own, compose), compose);
    };
    let project_override = root.join(override_of(compose));
    let project_override = project_override.is_file().then(|| project_override.to_string_lossy().into_owned());
    plan_env(&root.join(compose).to_string_lossy(), project_override.as_deref(), &plan.to_string_lossy())
}

/// A linked worktree has a `.git` file naming its folder in the repo's git
/// folder; the main checkout has the git folder itself.
pub(crate) fn is_linked_worktree(worktree_path: &str) -> bool {
    Path::new(worktree_path).join(".git").is_file()
}

/// The worktree's compose, under whichever of Docker's names the project uses.
pub fn task_compose(worktree_path: &str) -> Option<&'static str> {
    project_compose(|name| Path::new(worktree_path).join(name).is_file())
}

/// A file of the worktree as committed (`git show HEAD:<relative>`).
pub(crate) fn committed(worktree_path: &str, relative: &str) -> Option<String> {
    let out = Command::new("git").args(["show", &format!("HEAD:{relative}")]).current_dir(worktree_path).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

// Every host port the worktree's plan holds: its pages and its blocks.
fn held_ports(plan: &WorktreePlan) -> Vec<u16> {
    let mut held = Vec::new();
    for service in &plan.services {
        for &(host, _) in &service.ports {
            held.push(host);
        }
        for block in &service.blocks {
            held.extend(block.host_ports());
        }
    }
    held
}

// Bento's ledger of every worktree's ports (`environment::ledger`), in the
// user's home on any system. None in tests: they never touch the user's.
#[cfg(test)]
fn ledger_path() -> Option<std::path::PathBuf> {
    None
}

#[cfg(not(test))]
fn ledger_path() -> Option<std::path::PathBuf> {
    Some(bento_core::bento_home()?.join("worktree-ports.json"))
}

fn read_ledger() -> Ledger {
    let Some(path) = ledger_path() else { return Ledger::default() };
    parse_ledger(&std::fs::read_to_string(path).unwrap_or_default())
}

// Written whole to a file beside it, then moved into place: a reader never
// sees half of it.
fn write_ledger(ledger: &Ledger) {
    let Some(path) = ledger_path() else { return };
    let Some(directory) = path.parent() else { return };
    let _ = std::fs::create_dir_all(directory);
    let partial = path.with_extension("json.partial");
    if std::fs::write(&partial, ledger_text(ledger)).is_ok() {
        let _ = std::fs::rename(&partial, &path);
    }
}

// Each network fixing its subnet gets one of its own, the same size: the
// one this worktree already has (so its ports do not move while it runs),
// else the first free one after main's. Two stacks on one subnet would not
// both start. Networks Docker numbers itself are each stack's anyway.
fn worktree_subnets(base: &str, previous: &str, worktree_path: &str, claimed: &[String]) -> Result<Vec<Subnet>, String> {
    let wanted = static_networks(base);
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let had = static_networks(previous);
    let mut used = used_subnets(worktree_path, claimed);
    let mut subnets = Vec::new();
    for (network, main) in wanted {
        let kept = kept_subnet(&had, &network, &main);
        let own = match kept {
            Some(own) => own,
            None => free_after(&main, &used).ok_or("no free subnet available in range")?,
        };
        used.push(own);
        subnets.push(Subnet { network, main, own });
    }
    Ok(subnets)
}

/// The worktree's subnets as they are shown: `10.189.11.0/24, 10.51.0.0/16`.
pub(crate) fn subnets_text(plan: &WorktreePlan) -> String {
    let mut parts = Vec::new();
    for subnet in &plan.subnets {
        parts.push(subnet.own.to_string());
    }
    parts.join(", ")
}

pub(crate) fn page_urls(plan: &WorktreePlan) -> Vec<ServiceUrl> {
    let mut urls = Vec::new();
    for service in &plan.services {
        let Some(&(first_host, _)) = service.ports.first() else { continue };
        let url_base = crate::pages::base_path(Some(&service.container), first_host);
        for &(host, container) in &service.ports {
            urls.push(ServiceUrl { service: service.name.clone(), url: format!("{}{}", page_url(host, container), url_base) });
        }
    }
    urls
}

/// The main checkout of a worktree: its `.git` file points into the main
/// repo's `.git/worktrees/<name>`. None for the main checkout itself.
pub(crate) fn main_checkout(worktree_path: &str) -> Option<std::path::PathBuf> {
    Some(Path::new(&main_git_dir(worktree_path)?).parent()?.to_path_buf())
}

// The main repository's `.git` of a worktree, mounted in its containers so git
// resolves the worktree's gitdir pointer there (needed for yarn install).
fn main_git_dir(worktree_path: &str) -> Option<String> {
    let pointer = std::fs::read_to_string(Path::new(worktree_path).join(".git")).ok()?;
    let gitdir = pointer.lines().find_map(|line| line.strip_prefix("gitdir:"))?.trim().to_string();
    // `worktree.useRelativePaths` writes it relative to the worktree.
    let gitdir = match Path::new(&gitdir).is_absolute() {
        true => std::path::PathBuf::from(gitdir),
        false => Path::new(worktree_path).join(gitdir).canonicalize().ok()?,
    };
    let main_git = gitdir.parent()?.parent()?;
    main_git.to_str().map(String::from)
}

// The stack files of the repository's other worktrees (Bento's own, and the
// project's compose an earlier Bento rewrote): their ports are theirs even
// with their stacks stopped. The main checkout's are read on their own.
fn sibling_stacks(worktree_path: &str, main: Option<&Path>, files: &[&str]) -> Vec<String> {
    let Ok(out) = Command::new("git").args(["worktree", "list", "--porcelain"]).current_dir(worktree_path).output() else {
        return Vec::new();
    };
    // Compared resolved: the same folder may come spelled another way (a
    // symlink, /tmp and /private/tmp), and taking itself for another worktree
    // would move its own ports every time.
    let this = resolved(Path::new(worktree_path));
    let main = main.map(resolved);
    let mut overrides = Vec::new();
    for path in other_worktrees(&String::from_utf8_lossy(&out.stdout), worktree_path) {
        let other = resolved(Path::new(&path));
        let is_main = main.as_deref() == Some(other.as_path());
        if is_main || other == this {
            continue;
        }
        for file in files {
            let Ok(content) = std::fs::read_to_string(Path::new(&path).join(file)) else { continue };
            overrides.push(content);
        }
        if let Some(content) = crate::stack_files::plan_of(&path) {
            overrides.push(content);
        }
    }
    overrides
}

fn resolved(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// The paths `git worktree list --porcelain` gives, but `this` one.
fn other_worktrees(porcelain: &str, this: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in porcelain.lines() {
        let Some(path) = line.strip_prefix("worktree ") else { continue };
        if path == this {
            continue;
        }
        paths.push(path.to_string());
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan_of(path: &str) -> String {
        std::fs::read_to_string(crate::stack_files::stack_file(path).unwrap()).unwrap()
    }

    fn compose_files(path: &str) -> String {
        let mut files = String::new();
        for (key, value) in stack_env(path) {
            if key == "COMPOSE_FILE" {
                files = value;
            }
        }
        files
    }

    /// Creating a worktree's environment touches no file of the project:
    /// the plan lives in Bento's folder and compose is told to load it.
    #[test]
    fn a_worktree_s_plan_is_kept_outside_it_and_its_files_stay_untouched() {
        let root = crate::test_support::temporary_directory("compose-yaml");
        crate::test_support::init_linked_worktree(&root);
        std::fs::write(root.join("compose.yaml"), "services:\n  web:\n    image: nginx\n    ports:\n      - \"3000:3000\"\n").unwrap();
        let path = root.to_str().unwrap();
        assert_eq!(task_compose(path), Some("compose.yaml"));
        let before = std::fs::read_dir(&root).unwrap().count();

        isolate(path).unwrap();

        assert_eq!(std::fs::read_dir(&root).unwrap().count(), before, "nothing written into the worktree");
        let plan = plan_of(path);
        assert!(plan.contains("ports: !override\n      - \"127.0.0.1:"), "{plan}");
        let files = compose_files(path);
        assert!(files.ends_with(&crate::stack_files::stack_file(path).unwrap().to_string_lossy().to_string()), "{files}");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_project_keeping_its_own_override_keeps_it_and_bento_s_plan_comes_after() {
        let root = crate::test_support::temporary_directory("own-override");
        crate::test_support::init_linked_worktree(&root);
        let base = "services:\n  web:\n    image: nginx\n    ports:\n      - \"3000:3000\"\n";
        let own = "services:\n  worker:\n    image: busybox\n    ports:\n      - \"9000:9000\"\n";
        std::fs::write(root.join("docker-compose.yml"), base).unwrap();
        std::fs::write(root.join("docker-compose.override.yml"), own).unwrap();
        // Forced: the test repo's ignores may list the override.
        let add = vec!["add", "-f", "docker-compose.yml", "docker-compose.override.yml"];
        for args in [add, vec!["commit", "-qm", "base"]] {
            assert!(Command::new("git").args(args).current_dir(&root).status().unwrap().success());
        }
        let path = root.to_str().unwrap();
        isolate(path).unwrap();

        assert_eq!(std::fs::read_to_string(root.join("docker-compose.override.yml")).unwrap(), own);
        assert!(!root.join("docker-compose.bento.yml").exists());
        let plan = plan_of(path);
        assert!(plan.contains("  worker:\n"), "{plan}");
        assert!(plan.contains(":9000\""), "{plan}");
        // The project's own ports are main's: the worktree gets its own.
        assert!(!plan.contains("127.0.0.1:9000:9000"), "{plan}");
        let files = compose_files(path);
        assert!(files.contains("docker-compose.yml;") && files.contains("docker-compose.override.yml;"), "{files}");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(root);
    }

    /// An earlier Bento wrote the plan into the worktree: its ports are
    /// kept, and the file goes, or compose would load both.
    #[test]
    fn a_plan_an_earlier_bento_left_in_the_worktree_moves_out_with_its_ports() {
        let root = crate::test_support::temporary_directory("legacy-override");
        crate::test_support::init_linked_worktree(&root);
        std::fs::write(root.join("docker-compose.yml"), "services:\n  web:\n    image: nginx\n    ports:\n      - \"3000:3000\"\n").unwrap();
        let legacy = "services:\n  web:\n    container_name: x-web\n    ports: !override\n      - \"127.0.0.1:23456:3000\"\n    environment:\n      BENTO_SERVICE_WEB: \"web\"\n";
        std::fs::write(root.join("docker-compose.override.yml"), legacy).unwrap();
        let path = root.to_str().unwrap();

        isolate(path).unwrap();

        assert!(!root.join("docker-compose.override.yml").exists());
        assert!(plan_of(path).contains("127.0.0.1:23456:3000"), "{}", plan_of(path));
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(root);
    }

    /// `worktree.useRelativePaths` writes the worktree's pointer relative to
    /// it: the main checkout was not found and nothing was planned against it.
    #[test]
    fn a_worktree_pointing_at_its_repo_relatively_still_finds_its_main_checkout() {
        let root = crate::test_support::temporary_directory("relative-gitdir");
        let main = root.join("app");
        let worktree = root.join("app.worktrees").join("feat-x");
        std::fs::create_dir_all(main.join(".git/worktrees/feat-x")).unwrap();
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: ../../app/.git/worktrees/feat-x\n").unwrap();

        let found = main_checkout(worktree.to_str().unwrap()).unwrap();

        assert_eq!(std::fs::canonicalize(found).unwrap(), std::fs::canonicalize(&main).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Tech Review opened the environment of the branch the main checkout
    /// is on, and main got a plan of Bento's: ▶ on main would have loaded it,
    /// renaming main's containers. Main is never planned, and a plan left
    /// for it is never loaded.
    #[test]
    fn the_main_checkout_is_never_planned_nor_started_with_a_plan() {
        let root = crate::test_support::temporary_directory("main-never");
        crate::test_support::init_test_git_repo(&root);
        std::fs::write(root.join("docker-compose.yml"), "services:\n  web:\n    image: nginx\n    ports:\n      - \"3000:3000\"\n").unwrap();
        let path = root.to_str().unwrap();

        assert_eq!(isolate(path).unwrap_err(), String::from(crate::errors::DockerError::MainCheckout));
        let plan = crate::stack_files::stack_file(path).unwrap();
        assert!(!plan.exists(), "no plan written for main");

        std::fs::create_dir_all(plan.parent().unwrap()).unwrap();
        std::fs::write(&plan, "services: {}\n").unwrap();
        assert!(!compose_files(path).contains(&plan.to_string_lossy().to_string()), "a stale plan is not loaded for main");
        crate::stack_files::forget(path);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A `.env` copied from main may name main's project: the worktree's
    /// stack is still its own, or `up --remove-orphans` would take main's.
    #[test]
    fn a_worktree_s_stack_is_its_own_compose_project_and_main_s_is_left_alone() {
        let root = crate::test_support::temporary_directory("own-project");
        crate::test_support::init_test_git_repo(&root);
        std::fs::write(root.join("docker-compose.yml"), "services:\n  web:\n    image: nginx\n").unwrap();
        for args in [vec!["add", "-f", "docker-compose.yml"], vec!["commit", "-qm", "base"]] {
            assert!(Command::new("git").args(args).current_dir(&root).status().unwrap().success());
        }
        let linked = root.with_file_name(format!("{}.worktrees", root.file_name().unwrap().to_string_lossy())).join("feat-x");
        let added = Command::new("git").args(["worktree", "add", "-q", "-b", "feat/x"]).arg(&linked).current_dir(&root).status().unwrap();
        assert!(added.success());

        let project = |path: &Path| -> Option<String> {
            let mut found = None;
            for (key, value) in stack_env(path.to_str().unwrap()) {
                if key == "COMPOSE_PROJECT_NAME" {
                    found = Some(value);
                }
            }
            found
        };
        let expected = bento_core::worktree_names::compose_project(linked.to_str().unwrap());
        assert_eq!(project(&linked), Some(expected));
        assert_eq!(project(&root), None);
        let _ = std::fs::remove_dir_all(linked.parent().unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_a_linked_worktree_gets_a_port_of_its_own_never_the_main_checkout() {
        let root = crate::test_support::temporary_directory("worktree-port");
        let main = root.join("main");
        crate::test_support::init_test_git_repo(&main);
        std::fs::write(main.join("a"), "x").unwrap();
        for args in [vec!["add", "a"], vec!["commit", "-qm", "a"], vec!["worktree", "add", "-q", "../linked", "-b", "linked"]] {
            assert!(Command::new("git").args(args).current_dir(&main).status().unwrap().success());
        }
        assert_eq!(worktree_port(main.to_str().unwrap()), None);
        assert!(worktree_port(root.join("linked").to_str().unwrap()).is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn every_other_worktree_of_the_repository_is_listed() {
        let porcelain = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /repo-wt/a\nHEAD def\nbranch refs/heads/a\n\nworktree /repo-wt/b\nHEAD 123\ndetached\n";
        assert_eq!(other_worktrees(porcelain, "/repo-wt/a"), vec!["/repo".to_string(), "/repo-wt/b".to_string()]);
    }

    #[test]
    fn a_repository_without_other_worktrees_lists_none() {
        assert!(other_worktrees("worktree /repo\nHEAD abc\n", "/repo").is_empty());
    }
}
