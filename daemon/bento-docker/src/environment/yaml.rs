//! A worktree's plan written as the compose override that applies it.

use super::{block_item, PlannedService, WorktreePlan};
use crate::isolate_ports::{ports_block, services_env_block};

/// The compose override that runs the worktree's stack beside the main one:
/// its own subnet (when the stack has static addresses), container names,
/// ports and addresses, and `git_dir` (the main repository's `.git`) mounted
/// so git works inside the containers of a worktree.
pub fn override_yaml(plan: &WorktreePlan, git_dir: Option<&str>) -> String {
    let mut yaml = crate::own_names::written(&plan.own_names);
    if let Some(project) = &plan.project {
        yaml.push_str(&format!("name: {project}\n"));
    }
    if !plan.subnets.is_empty() {
        yaml.push_str("networks:\n");
        for subnet in &plan.subnets {
            yaml.push_str(&format!("  {}:\n    ipam:\n      config:\n        - subnet: {}\n", subnet.network, subnet.own));
        }
        yaml.push('\n');
    }
    yaml.push_str("services:\n");
    let environment = services_env_block(&addresses(plan));
    for service in &plan.services {
        yaml.push_str(&format!("  {}:\n    container_name: {}\n", service.name, service.container));
        if let Some(image) = image_of(plan, &service.name) {
            yaml.push_str(&format!("    image: {image}\n"));
        }
        yaml.push_str(&ports(service));
        yaml.push_str(&with_own_variables(&environment, own_variables(plan, &service.name)));
        yaml.push_str(&labels_block(plan.state.proxy_off.contains(&service.name)));
        let proxy = own_proxy_of(plan, &service.name);
        if let Some(proxy) = proxy {
            yaml.push_str(&command_block(&proxy.command));
        }
        yaml.push_str(&volumes_block(git_dir, proxy));
        if service.addresses.is_empty() {
            continue;
        }
        yaml.push_str("    networks:\n");
        for address in &service.addresses {
            yaml.push_str(&format!("      {}:\n        ipv4_address: {}\n", address.network, address.ip));
        }
    }
    yaml.push_str(&volumes(plan));
    // The plan's tag: its own text's, so any change gives another.
    let tag = format!("{:016x}", bento_core::fnv::fnv1a(yaml.as_bytes()));
    yaml.replace(TAG_PLACEHOLDER, &tag)
}

/// The label each service of a plan carries: the plan it was made from.
pub const PLAN_LABEL: &str = "bento.plan";
const TAG_PLACEHOLDER: &str = "@@bento-plan-tag@@";

/// The tag of a written plan, if it has one.
pub fn plan_tag_of(yaml: &str) -> Option<String> {
    let marker = format!("{PLAN_LABEL}: \"");
    for line in yaml.lines() {
        let Some(rest) = line.trim().strip_prefix(&marker) else { continue };
        let Some(tag) = rest.strip_suffix('"') else { continue };
        return Some(tag.to_string());
    }
    None
}

// Its labels: the plan's tag, and kept out of a shared Traefik when it
// would be found there.
fn labels_block(proxy_off: bool) -> String {
    let mut block = String::from("    labels:\n");
    if proxy_off {
        block.push_str(PROXY_OFF);
    }
    block.push_str(&format!("      {PLAN_LABEL}: \"{TAG_PLACEHOLDER}\"\n"));
    block
}

// The stack's own proxy, when `service` is it.
fn own_proxy_of<'a>(plan: &'a WorktreePlan, service: &str) -> Option<&'a crate::stack_proxy::OwnProxy> {
    let proxy = plan.own_proxy.as_ref()?;
    if proxy.service != service {
        return None;
    }
    Some(proxy)
}

fn command_block(command: &[String]) -> String {
    let mut block = String::from("    command:\n");
    for arg in command {
        block.push_str(&format!("      - \"{}\"\n", quoted(arg)));
    }
    block
}

// Main's `.git` (git works inside a worktree's containers) and, for the
// stack's own proxy, Bento's routes file where it reads its files.
fn volumes_block(git_dir: Option<&str>, proxy: Option<&crate::stack_proxy::OwnProxy>) -> String {
    let mut lines = String::new();
    let git_dir = git_dir.unwrap_or_default();
    if is_container_path(git_dir) {
        lines.push_str(&format!("      - {git_dir}:{git_dir}:ro\n"));
    }
    let routes = routes_mount(proxy);
    if !routes.is_empty() {
        lines.push_str(&format!("      - \"{}\"\n", quoted(&routes)));
    }
    if let Some(proxy) = proxy {
        for (source, target) in &proxy.mounts {
            lines.push_str(&format!("      - \"{}\"\n", quoted(&format!("{source}:{target}:ro"))));
        }
    }
    if lines.is_empty() {
        return lines;
    }
    format!("    volumes:\n{lines}")
}

// `file:inside:ro` of the proxy's routes file; empty without one.
fn routes_mount(proxy: Option<&crate::stack_proxy::OwnProxy>) -> String {
    let Some(proxy) = proxy else { return String::new() };
    if proxy.routes_file.is_empty() {
        return String::new();
    }
    format!("{}:{}:ro", proxy.routes_file, proxy.routes_at)
}

/// Kept out of a shared Traefik: main's names stay main's alone.
const PROXY_OFF: &str = "      traefik.enable: \"false\"\n";

fn own_variables<'a>(plan: &'a WorktreePlan, service: &str) -> &'a [(String, String)] {
    for (name, variables) in &plan.environment {
        if name == service {
            return variables;
        }
    }
    &[]
}

const ENVIRONMENT_HEAD: &str = "    environment:\n";

// The environment block every service gets, with this one's own variables.
fn with_own_variables(shared: &str, own: &[(String, String)]) -> String {
    let mut yaml = shared.to_string();
    if own.is_empty() {
        return yaml;
    }
    if yaml.is_empty() {
        yaml.push_str(ENVIRONMENT_HEAD);
    }
    for (variable, value) in own {
        yaml.push_str(&format!("      {variable}: \"{}\"\n", quoted(value)));
    }
    yaml
}

// A value inside YAML double quotes, read by Compose as written: its `$`
// doubled so it is not a variable to fill in.
fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "$$")
}

// The host's path is mounted at the same path inside the container, so git
// finds it: only a Unix path is one. A Windows path (`C:\\…`) is not.
fn is_container_path(path: &str) -> bool {
    path.starts_with('/')
}

fn image_of<'a>(plan: &'a WorktreePlan, service: &str) -> Option<&'a str> {
    for (name, image) in &plan.state.images {
        if name == service {
            return Some(image);
        }
    }
    None
}

// Its own volumes: a name of its own, never external, so Compose makes them.
fn volumes(plan: &WorktreePlan) -> String {
    if plan.state.volumes.is_empty() {
        return String::new();
    }
    let mut yaml = String::from("volumes:\n");
    for (key, name) in &plan.state.volumes {
        yaml.push_str(&format!("  {key}:\n    name: {name}\n    external: false\n"));
    }
    yaml
}

// Its pages and blocks, replacing the base compose's (`!override`).
fn ports(service: &PlannedService) -> String {
    let mut yaml = ports_block(&service.ports);
    if service.blocks.is_empty() {
        return yaml;
    }
    if yaml.is_empty() {
        yaml.push_str("    ports: !override\n");
    }
    for block in &service.blocks {
        yaml.push_str(&format!("      - {}\n", block_item(block)));
    }
    yaml
}

// Where each service of the worktree is: its address on the worktree's subnet,
// else its name, which the worktree's own network resolves to its container.
fn addresses(plan: &WorktreePlan) -> Vec<(String, String)> {
    let mut addresses = Vec::with_capacity(plan.services.len());
    for service in &plan.services {
        let address = match service.ip() {
            Some(ip) => ip.to_string(),
            None => service.name.clone(),
        };
        addresses.push((service.name.clone(), address));
    }
    addresses
}
