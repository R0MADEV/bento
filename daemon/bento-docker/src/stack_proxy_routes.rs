//! The routes a stack's own Traefik reads from Docker's labels
//! (`traefik.http.routers.*`, `services.*`, `middlewares.*`), written as the
//! file its file provider reads: the same tree, each service's server the
//! compose service by name on the worktree's network.

use std::collections::BTreeMap;

use crate::compose_config::ResolvedService;
use crate::host_names::{hosts_of, label_value, path_of};

const ROUTERS: &str = "traefik.http.routers.";
const SERVICES: &str = "traefik.http.services.";
const MIDDLEWARES: &str = "traefik.http.middlewares.";
const ENABLE: &str = "traefik.enable";
const DISABLED: &str = "false";
const SERVER_PORT: &str = "loadbalancer.server.port";
const SERVER_SCHEME: &str = "loadbalancer.server.scheme";
const SERVICE_KEY: &str = "service";
const ENTRYPOINTS_KEY: &str = "entrypoints";
const RULE_KEY: &str = "rule";
const TLS_KEY: &str = "tls";
const TRUE: &str = "true";
// Docker's names are the file's here: the routes all live in one file.
const DOCKER_PROVIDER: &str = "@docker";
const FILE_PROVIDER: &str = "@file";
const LISTS: [&str; 2] = [ENTRYPOINTS_KEY, "middlewares"];
const HTTPS_PORT: u16 = 443;
const DEFAULT_SCHEME: &str = "http";

/// A configuration tree: a value, or named branches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Leaf(String),
    Branch(BTreeMap<String, Node>),
}

impl Node {
    // Sets `value` at the dotted `path`; a branch wins over a value it meets
    // (`tls=true` beside `tls.certresolver=x`).
    fn insert(&mut self, path: &str, value: &str) {
        if let Node::Leaf(_) = self {
            *self = Node::Branch(BTreeMap::new());
        }
        let Node::Branch(children) = self else { return };
        let Some((first, rest)) = path.split_once('.') else {
            if !children.contains_key(path) {
                children.insert(path.to_string(), Node::Leaf(value.to_string()));
            }
            return;
        };
        let child = children.entry(first.to_string()).or_insert_with(|| Node::Branch(BTreeMap::new()));
        child.insert(rest, value);
    }

    fn leaf(&self, key: &str) -> Option<&str> {
        let Node::Branch(children) = self else { return None };
        let Some(Node::Leaf(value)) = children.get(key) else { return None };
        Some(value)
    }
}

/// The routes of the worktree's services, gathered one service at a time.
#[derive(Debug, Default)]
pub struct Routes {
    routers: BTreeMap<String, Node>,
    servers: BTreeMap<String, String>,
    middlewares: BTreeMap<String, Node>,
}

impl Routes {
    /// Adds the routes `service`'s labels give, unless it is kept out.
    pub fn add(&mut self, service: &ResolvedService) {
        if label_value(&service.labels, ENABLE) == Some(DISABLED) {
            return;
        }
        let mut ports: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut routers = Vec::new();
        for (label, value) in &service.labels {
            let value = value.replace(DOCKER_PROVIDER, FILE_PROVIDER);
            if let Some((router, key)) = split(label, ROUTERS) {
                self.routers.entry(router.to_string()).or_insert_with(|| Node::Branch(BTreeMap::new())).insert(key, &value);
                if !routers.contains(&router) {
                    routers.push(router);
                }
                continue;
            }
            if let Some((name, key)) = split(label, SERVICES) {
                let entry = ports.entry(name.to_string()).or_default();
                if key == SERVER_PORT {
                    entry.0 = value;
                } else if key == SERVER_SCHEME {
                    entry.1 = value;
                }
                continue;
            }
            if let Some((name, key)) = split(label, MIDDLEWARES) {
                self.middlewares.entry(name.to_string()).or_insert_with(|| Node::Branch(BTreeMap::new())).insert(key, &value);
            }
        }
        for (name, (port, scheme)) in &ports {
            let port = if port.is_empty() { first_port(service) } else { port.clone() };
            if port.is_empty() {
                continue;
            }
            let scheme = if scheme.is_empty() { DEFAULT_SCHEME } else { scheme.as_str() };
            self.servers.insert(name.clone(), format!("{scheme}://{}:{port}", service.name));
        }
        self.bind_routers(service, &routers, &ports);
    }

    // A router naming no service goes to the one its container defines, or
    // to the container's own port, as Docker's provider does.
    // One whose service cannot be told (its container defines several) is
    // left out, as that provider leaves it.
    fn bind_routers(&mut self, service: &ResolvedService, routers: &[&str], ports: &BTreeMap<String, (String, String)>) {
        for router in routers {
            let Some(node) = self.routers.get_mut(*router) else { continue };
            if node.leaf(SERVICE_KEY).is_some() {
                continue;
            }
            let Some(name) = self.service_for(service, ports) else {
                self.routers.remove(*router);
                continue;
            };
            let Some(node) = self.routers.get_mut(*router) else { continue };
            node.insert(SERVICE_KEY, &name);
        }
    }

    // The service a router naming none goes to: the container's only one,
    // else one of its own port when it defines none.
    fn service_for(&mut self, service: &ResolvedService, ports: &BTreeMap<String, (String, String)>) -> Option<String> {
        if ports.len() == 1 {
            return ports.keys().next().cloned();
        }
        if !ports.is_empty() {
            return None;
        }
        let port = first_port(service);
        if port.is_empty() {
            return None;
        }
        let name = format!("bento-{}", service.name);
        self.servers.insert(name.clone(), format!("{DEFAULT_SCHEME}://{}:{port}", service.name));
        Some(name)
    }

    /// `(host, path, entrypoint port, tls)` of each router's `Host(...)`.
    pub fn hosts(&self, entrypoints: &[(String, u16)]) -> Vec<(String, String, u16, bool)> {
        let mut found = Vec::new();
        for node in self.routers.values() {
            let Some(rule) = node.leaf(RULE_KEY) else { continue };
            let tls = has_tls(node);
            let Some(port) = entry_port(node.leaf(ENTRYPOINTS_KEY), entrypoints, tls) else { continue };
            let path = path_of(rule);
            for host in hosts_of(rule) {
                found.push((host, path.clone(), port, tls));
            }
        }
        found
    }

    /// The file Traefik's file provider reads.
    pub fn yaml(&self) -> String {
        let mut yaml = String::from("http:\n");
        if !self.routers.is_empty() {
            yaml.push_str("  routers:\n");
            for (name, node) in &self.routers {
                yaml.push_str(&format!("    {name}:\n"));
                write_node(&mut yaml, node, 6);
            }
        }
        if !self.servers.is_empty() {
            yaml.push_str("  services:\n");
            for (name, url) in &self.servers {
                yaml.push_str(&format!("    {name}:\n      loadBalancer:\n        servers:\n          - url: {}\n", quoted(url)));
            }
        }
        if !self.middlewares.is_empty() {
            yaml.push_str("  middlewares:\n");
            for (name, node) in &self.middlewares {
                yaml.push_str(&format!("    {name}:\n"));
                write_node(&mut yaml, node, 6);
            }
        }
        yaml
    }
}

// `(name, rest)` of a label under `prefix` (`traefik.http.routers.app.rule`
// → `("app", "rule")`).
fn split<'a>(label: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let rest = label.strip_prefix(prefix)?;
    rest.split_once('.')
}

// The container port of a service publishing or exposing one.
fn first_port(service: &ResolvedService) -> String {
    let Some(port) = service.ports.first() else { return String::new() };
    port.target.to_string()
}

fn has_tls(node: &Node) -> bool {
    let Node::Branch(children) = node else { return false };
    match children.get(TLS_KEY) {
        Some(Node::Leaf(value)) => value == TRUE,
        Some(Node::Branch(_)) => true,
        None => false,
    }
}

// The port of the router's first entrypoint; with none named, it listens on
// every one: the TLS one for a TLS router, else the first.
fn entry_port(named: Option<&str>, entrypoints: &[(String, u16)], tls: bool) -> Option<u16> {
    if let Some(names) = named {
        let first = names.split(',').next().unwrap_or_default().trim();
        for (name, port) in entrypoints {
            if name == first {
                return Some(*port);
            }
        }
        return None;
    }
    for (_, port) in entrypoints {
        if tls == (*port == HTTPS_PORT) {
            return Some(*port);
        }
    }
    let (_, port) = entrypoints.first()?;
    Some(*port)
}

fn write_node(yaml: &mut String, node: &Node, indent: usize) {
    let Node::Branch(children) = node else { return };
    let pad = " ".repeat(indent);
    for (key, child) in children {
        let shown = if key == ENTRYPOINTS_KEY { "entryPoints" } else { key.as_str() };
        match child {
            Node::Leaf(value) if key == TLS_KEY => write_tls(yaml, &pad, value),
            Node::Leaf(value) if LISTS.contains(&key.as_str()) => yaml.push_str(&format!("{pad}{shown}: {}\n", list(value))),
            Node::Leaf(value) => yaml.push_str(&format!("{pad}{shown}: {}\n", quoted(value))),
            Node::Branch(_) => {
                yaml.push_str(&format!("{pad}{shown}:\n"));
                write_node(yaml, child, indent + 2);
            }
        }
    }
}

// `tls=true` is TLS with the defaults; `tls=false`, none.
fn write_tls(yaml: &mut String, pad: &str, value: &str) {
    if value != TRUE {
        return;
    }
    yaml.push_str(&format!("{pad}{TLS_KEY}: {{}}\n"));
}

// `a,b` as a YAML list of quoted items.
fn list(value: &str) -> String {
    let mut items = Vec::new();
    for item in value.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        items.push(format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")));
    }
    format!("[{}]", items.join(", "))
}

fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}
