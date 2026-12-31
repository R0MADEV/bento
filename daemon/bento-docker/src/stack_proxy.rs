//! A project's own Traefik, inside its stack (ZetesisPortal's): a worktree's
//! services keep their labels off, so main's proxy never routes them, and
//! the worktree's proxy is given their routes in a file of Bento's instead,
//! reading only the worktree's containers. Main's names (`app.localhost`)
//! are the worktree's on the port its proxy is published on.

use crate::compose_config::{Resolved, ResolvedService};
use crate::environment::PlannedService;
use crate::own_names::OwnName;
use crate::stack_proxy_routes::Routes;

/// The stack's own proxy as the worktree runs it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnProxy {
    pub service: String,
    /// Its command as planned: the project's, reading only the worktree's
    /// containers, and a directory of files when it read none.
    pub command: Vec<String>,
    /// Where Bento's routes file is, inside its container.
    pub routes_at: String,
    /// `(entrypoint, container port)` it listens on.
    pub entrypoints: Vec<(String, u16)>,
    /// The routes file: the worktree's services' labels as file routes.
    pub routes: String,
    /// `(host, path, entrypoint port, tls)` of each router's names.
    pub hosts: Vec<(String, String, u16, bool)>,
    /// Where Bento keeps the routes file on this machine, once written.
    pub routes_file: String,
    /// `(source, target)` it mounts besides: the project's own files' folder,
    /// read inside Bento's.
    pub mounts: Vec<(String, String)>,
}

const TRAEFIK_IMAGE: &str = "traefik";
const DOCKER_PROVIDER: &str = "--providers.docker";
const FILE_DIRECTORY: &str = "--providers.file.directory=";
const FILE_NAME: &str = "--providers.file.filename=";
const ENTRYPOINT: &str = "--entrypoints.";
const ADDRESS: &str = ".address=";
const BENTO_DIRECTORY: &str = "/etc/traefik/bento";
const ROUTES_FILE: &str = "bento-worktree.yml";
const PROJECT_FOLDER: &str = "project";
const PROJECT_LABEL: &str = "com.docker.compose.project";

/// The proxy of `resolved` that is the stack's own: a Traefik service
/// reading Docker's labels. None for one reading a single file (Traefik
/// takes a file or a directory, not both), or a stack routed from outside.
pub fn own_proxy(resolved: &Resolved, project: &str) -> Option<OwnProxy> {
    let proxy = proxy_service(resolved)?;
    // Bento's folder is the one it reads (the project's may be read-only, no
    // file can go in it); the project's is read inside it, as it is.
    let mut command = Vec::new();
    let mut mounts = Vec::new();
    for arg in &proxy.command {
        if arg.starts_with(FILE_NAME) {
            return None;
        }
        let Some(directory) = arg.strip_prefix(FILE_DIRECTORY) else {
            command.push(arg.clone());
            continue;
        };
        let Some(source) = source_of(proxy, directory.trim_end_matches('/')) else { continue };
        mounts.push((source, format!("{BENTO_DIRECTORY}/{PROJECT_FOLDER}")));
    }
    command.push(format!("{FILE_DIRECTORY}{BENTO_DIRECTORY}"));
    command.push(format!("{DOCKER_PROVIDER}.constraints=Label(`{PROJECT_LABEL}`,`{project}`)"));
    let entrypoints = entrypoints_of(&proxy.command);
    let mut routes = Routes::default();
    for service in &resolved.services {
        if service.name != proxy.name {
            routes.add(service);
        }
    }
    let hosts = routes.hosts(&entrypoints);
    Some(OwnProxy {
        service: proxy.name.clone(),
        command,
        routes_at: format!("{BENTO_DIRECTORY}/{ROUTES_FILE}"),
        entrypoints,
        routes: routes.yaml(),
        hosts,
        routes_file: String::new(),
        mounts,
    })
}

// A Traefik service of the stack reading Docker's labels.
fn proxy_service(resolved: &Resolved) -> Option<&ResolvedService> {
    for service in &resolved.services {
        let Some(image) = &service.image else { continue };
        if !image.contains(TRAEFIK_IMAGE) {
            continue;
        }
        if reads_labels(&service.command) {
            return Some(service);
        }
    }
    None
}

// What the proxy mounts at `target`.
fn source_of(proxy: &ResolvedService, target: &str) -> Option<String> {
    for (source, mounted_at) in &proxy.mounts {
        if mounted_at.trim_end_matches('/') == target {
            return Some(source.clone());
        }
    }
    None
}

fn reads_labels(command: &[String]) -> bool {
    for arg in command {
        if arg.starts_with(DOCKER_PROVIDER) {
            return true;
        }
    }
    false
}

// `(name, port)` of each `--entrypoints.<name>.address=:<port>`.
fn entrypoints_of(command: &[String]) -> Vec<(String, u16)> {
    let mut found = Vec::new();
    for arg in command {
        let Some(rest) = arg.strip_prefix(ENTRYPOINT) else { continue };
        let Some((name, address)) = rest.split_once(ADDRESS) else { continue };
        let Some((_, port)) = address.rsplit_once(':') else { continue };
        let Ok(port) = port.parse() else { continue };
        found.push((name.to_string(), port));
    }
    found
}

/// Main's names its proxy answers, as the worktree's own: the same name on
/// the host port the worktree publishes its entrypoint on.
pub fn own_names_of(proxy: &OwnProxy, planned: &[PlannedService]) -> Vec<OwnName> {
    let mut names = Vec::new();
    let Some(service) = planned_service(planned, &proxy.service) else { return names };
    for (host, path, entry_port, tls) in &proxy.hosts {
        let Some(host_port) = host_port_of(service, *entry_port) else { continue };
        let scheme = if *tls { "https" } else { "http" };
        names.push(OwnName { host: host.clone(), path: path.clone(), own: format!("{scheme}://{host}:{host_port}") });
    }
    names
}

fn planned_service<'a>(planned: &'a [PlannedService], name: &str) -> Option<&'a PlannedService> {
    planned.iter().find(|service| service.name == name)
}

fn host_port_of(service: &PlannedService, container: u16) -> Option<u16> {
    for (host, port) in &service.ports {
        if *port == container {
            return Some(*host);
        }
    }
    None
}

#[cfg(test)]
#[path = "stack_proxy_tests.rs"]
mod tests;
