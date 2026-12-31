//! A project's stack as Docker Compose itself resolves it
//! (`docker compose config --format json`): its `include`s, `extends`,
//! profiles, `.env` and variables applied, every port in one shape. The core
//! plans a worktree from this, never from the compose text as each project
//! happens to write it, so any compose Docker accepts is planned alike.
//!
//! It is turned into one canonical compose (two-space indent, short port
//! syntax), the only shape the planner reads, and into what the worktree must
//! not share with main: the images it builds, the volumes named outside the
//! project, the services on the machine's own network.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// A run of at least this many consecutive ports is a range (the media ports
/// of a call): Docker lists each port of a range alone.
const RANGE_MIN: usize = 3;
/// Every profile's services are the stack's: a worktree may start any.
const ALL_PROFILES: &str = "*";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPort {
    pub host_ip: Option<String>,
    pub published: u16,
    pub target: u16,
    pub udp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedService {
    pub name: String,
    /// Ports published on a fixed host port; Docker picks the others.
    pub ports: Vec<ResolvedPort>,
    /// `(network, ipv4_address)` of each static address.
    pub addresses: Vec<(String, String)>,
    pub image: Option<String>,
    pub builds: bool,
    pub host_network: bool,
    /// `(variable, value)` of its environment, its env files' included.
    pub environment: Vec<(String, String)>,
    /// `(label, value)` of its labels.
    pub labels: Vec<(String, String)>,
    /// The command it runs, one argument each.
    pub command: Vec<String>,
    /// `(source, target)` of what it mounts: a folder, or a volume's name.
    pub mounts: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNetwork {
    pub key: String,
    pub subnet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedVolume {
    pub key: String,
    pub name: String,
    pub external: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolved {
    pub project: String,
    pub services: Vec<ResolvedService>,
    pub networks: Vec<ResolvedNetwork>,
    pub volumes: Vec<ResolvedVolume>,
}

/// What a worktree's stack must hold apart from main's.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StateIsolation {
    /// `(service, image)`: the image it builds, tagged as the worktree's, so a
    /// build of the branch never replaces the one main runs.
    pub images: Vec<(String, String)>,
    /// `(main's image, the worktree's)`: the worktree's starts as a tag of
    /// main's, so starting it rebuilds nothing.
    pub seeds: Vec<(String, String)>,
    /// `(volume, name)`: a volume named outside the project (or external)
    /// given the worktree's own, so its data is never main's.
    pub volumes: Vec<(String, String)>,
    /// Services on the machine's own network: they bind the host's ports as
    /// main's do, which no plan can move.
    pub host_network: Vec<String>,
    /// Services a shared Traefik finds by their labels: the worktree's are
    /// kept out of it (`traefik.enable=false`).
    pub proxy_off: Vec<String>,
}

/// The resolved stack of `json` (`docker compose config --format json`).
pub fn parse(json: &str) -> Option<Resolved> {
    let root: Value = serde_json::from_str(json).ok()?;
    let mut resolved = Resolved { project: text(&root, "name").unwrap_or_default(), ..Resolved::default() };
    if let Some(services) = root.get("services").and_then(Value::as_object) {
        for (name, body) in services {
            resolved.services.push(service_of(name, body));
        }
    }
    if let Some(networks) = root.get("networks").and_then(Value::as_object) {
        for (key, body) in networks {
            resolved.networks.push(ResolvedNetwork { key: key.clone(), subnet: subnet_of(body) });
        }
    }
    if let Some(volumes) = root.get("volumes").and_then(Value::as_object) {
        for (key, body) in volumes {
            let name = text(body, "name").unwrap_or_else(|| key.clone());
            let external = flag(body, "external");
            resolved.volumes.push(ResolvedVolume { key: key.clone(), name, external });
        }
    }
    Some(resolved)
}

fn text(value: &Value, key: &str) -> Option<String> {
    let found = value.get(key)?.as_str()?;
    Some(found.to_string())
}

fn flag(value: &Value, key: &str) -> bool {
    let Some(found) = value.get(key) else { return false };
    found.as_bool() == Some(true)
}

fn service_of(name: &str, body: &Value) -> ResolvedService {
    let mut service = ResolvedService {
        name: name.to_string(),
        ports: Vec::new(),
        addresses: Vec::new(),
        image: text(body, "image"),
        builds: body.get("build").is_some(),
        host_network: text(body, "network_mode").as_deref() == Some("host"),
        environment: Vec::new(),
        labels: Vec::new(),
        command: command_of(body),
        mounts: mounts_of(body),
    };
    if let Some(ports) = body.get("ports").and_then(Value::as_array) {
        for port in ports {
            let Some(port) = port_of(port) else { continue };
            service.ports.push(port);
        }
    }
    if let Some(environment) = body.get("environment").and_then(Value::as_object) {
        for (variable, value) in environment {
            let Some(value) = value.as_str() else { continue };
            service.environment.push((variable.clone(), value.to_string()));
        }
    }
    if let Some(labels) = body.get("labels").and_then(Value::as_object) {
        for (label, value) in labels {
            let Some(value) = value.as_str() else { continue };
            service.labels.push((label.clone(), value.to_string()));
        }
    }
    if let Some(networks) = body.get("networks").and_then(Value::as_object) {
        for (network, attached) in networks {
            let Some(ip) = attached.get("ipv4_address").and_then(Value::as_str) else { continue };
            service.addresses.push((network.clone(), ip.to_string()));
        }
    }
    service
}

// `(source, target)` of each of its mounts that names a source.
fn mounts_of(body: &Value) -> Vec<(String, String)> {
    let mut mounts = Vec::new();
    let Some(volumes) = body.get("volumes").and_then(Value::as_array) else { return mounts };
    for volume in volumes {
        let (Some(source), Some(target)) = (text(volume, "source"), text(volume, "target")) else { continue };
        mounts.push((source, target));
    }
    mounts
}

// Its command, one argument each: Docker resolves it to a list.
fn command_of(body: &Value) -> Vec<String> {
    let mut command = Vec::new();
    let Some(args) = body.get("command").and_then(Value::as_array) else { return command };
    for arg in args {
        let Some(arg) = arg.as_str() else { continue };
        command.push(arg.to_string());
    }
    command
}

// A port Docker publishes on a fixed host port; none when it picks the port.
fn port_of(port: &Value) -> Option<ResolvedPort> {
    let target = u16::try_from(port.get("target")?.as_u64()?).ok()?;
    let published = match port.get("published")? {
        Value::String(text) => text.parse().ok()?,
        Value::Number(number) => u16::try_from(number.as_u64()?).ok()?,
        _ => return None,
    };
    let host_ip = text(port, "host_ip").filter(|ip| !ip.is_empty());
    let udp = text(port, "protocol").as_deref() == Some("udp");
    Some(ResolvedPort { host_ip, published, target, udp })
}

fn subnet_of(network: &Value) -> Option<String> {
    let configs = network.get("ipam")?.get("config")?.as_array()?;
    for config in configs {
        if let Some(subnet) = config.get("subnet").and_then(Value::as_str) {
            return Some(subnet.to_string());
        }
    }
    None
}

/// The stack as the one compose shape the planner reads.
pub fn canonical(resolved: &Resolved) -> String {
    crate::compose_canonical::write(resolved, RANGE_MIN)
}

const TRAEFIK_LABELS: &str = "traefik.";

/// What the worktree whose compose project is `project` must not share.
pub fn state_isolation(resolved: &Resolved, project: &str) -> StateIsolation {
    let mut isolation = StateIsolation::default();
    for service in &resolved.services {
        if service.host_network {
            isolation.host_network.push(service.name.clone());
        }
        if service.labels.iter().any(|(label, _)| label.starts_with(TRAEFIK_LABELS)) {
            isolation.proxy_off.push(service.name.clone());
        }
        // Building with no image name, Compose tags it after the project,
        // which is the worktree's already.
        if !service.builds {
            continue;
        }
        let Some(main_image) = service.image.as_ref() else { continue };
        let own = format!("{project}-{}", service.name);
        isolation.images.push((service.name.clone(), own.clone()));
        isolation.seeds.push((main_image.clone(), own));
    }
    for volume in &resolved.volumes {
        let is_projects = volume.name == format!("{}_{}", resolved.project, volume.key);
        if is_projects && !volume.external {
            continue;
        }
        isolation.volumes.push((volume.key.clone(), format!("{project}_{}", volume.key)));
    }
    isolation
}

/// The seeds to tag: the worktree's image missing, main's there.
pub fn images_to_seed(seeds: &[(String, String)], exists: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut to_tag = Vec::new();
    for (main, own) in seeds {
        if exists(own) || !exists(main) {
            continue;
        }
        to_tag.push((main.clone(), own.clone()));
    }
    to_tag
}

/// Tags main's image as the worktree's where the worktree has none yet:
/// instant, nothing copied, and a later build of the worktree's changes
/// only its own.
pub fn seed_images(seeds: &[(String, String)]) {
    let exists = |image: &str| crate::docker_output(&["image", "inspect", "--format", "{{.Id}}", image]).is_some_and(|id| !id.trim().is_empty());
    for (main, own) in images_to_seed(seeds, exists) {
        let _ = crate::docker_output(&["tag", &main, &own]);
    }
}

/// The stack Docker resolves from `files` in `dir`, every profile on; none
/// when Docker cannot say (not installed, a compose it rejects).
pub fn resolve(dir: &Path, files: &[&str]) -> Option<Resolved> {
    let docker = crate::docker_bin()?;
    let mut command = Command::new(docker);
    command.current_dir(dir).arg("compose");
    for file in files {
        command.args(["-f", file]);
    }
    command.args(["--profile", ALL_PROFILES, "config", "--format", "json"]);
    command.env_remove("COMPOSE_FILE").env_remove("COMPOSE_PROFILES").env_remove(crate::environment::PROJECT_NAME_VAR);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
#[path = "compose_config_tests.rs"]
mod tests;
