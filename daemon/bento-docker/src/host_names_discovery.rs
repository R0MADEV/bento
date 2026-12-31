//! Finding the proxy that answers this machine's names and its routes, with
//! nothing configured by anyone: the running Traefik container, the static
//! file it starts with (`--configFile`), the routes files that names
//! (`providers.file`), each read from this machine through its mounts.

use std::path::{Path, PathBuf};

use yaml_rust::YamlLoader;

use crate::host_names::{traefik_file_routes, NamedRoute};

const CONFIG_FLAG: &str = "--configFile=";
const FILE_FLAG: &str = "--providers.file.filename=";
const DIRECTORY_FLAG: &str = "--providers.file.directory=";
const TRAEFIK_IMAGE: &str = "traefik";

/// A bind mount: where on this machine, where in the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub destination: String,
}

/// The files (in the container) Traefik reads its routes from: those its
/// arguments name, and those its static file names.
pub fn routes_files(args: &[String], static_yaml: Option<&str>) -> Vec<String> {
    let mut files = Vec::new();
    for arg in args {
        for flag in [FILE_FLAG, DIRECTORY_FLAG] {
            let Some(path) = arg.strip_prefix(flag) else { continue };
            files.push(path.to_string());
        }
    }
    let Some(yaml) = static_yaml else { return files };
    let Ok(documents) = YamlLoader::load_from_str(yaml) else { return files };
    let Some(root) = documents.first() else { return files };
    let file = &root["providers"]["file"];
    for key in ["filename", "directory"] {
        let Some(path) = file[key].as_str() else { continue };
        if !files.iter().any(|known| known == path) {
            files.push(path.to_string());
        }
    }
    files
}

/// The static file Traefik starts with, in the container.
pub fn static_file(args: &[String]) -> Option<String> {
    for arg in args {
        if let Some(path) = arg.strip_prefix(CONFIG_FLAG) {
            return Some(path.to_string());
        }
    }
    None
}

/// `path` in the container, on this machine through `mounts`.
pub fn on_this_machine(path: &str, mounts: &[Mount]) -> Option<PathBuf> {
    for mount in mounts {
        if path == mount.destination {
            return Some(PathBuf::from(&mount.source));
        }
        let Some(inside) = path.strip_prefix(&format!("{}/", mount.destination.trim_end_matches('/'))) else { continue };
        return Some(Path::new(&mount.source).join(inside));
    }
    None
}

/// `(main ip, worktree ip)` of every address the worktree's plan moved, as
/// its redirect helpers rewrite them (`isolate_redirect`).
pub fn moves_in_plan(plan: &str) -> Vec<(String, String)> {
    let mut moves: Vec<(String, String)> = Vec::new();
    let mut rules = plan.split(MOVE_FROM);
    let _ = rules.next();
    for rule in rules {
        let Some(from) = rule.split_whitespace().next() else { continue };
        let Some((_, after)) = rule.split_once(MOVE_TO) else { continue };
        let Some(to) = after.split_whitespace().next() else { continue };
        let to = to.trim_matches(['"', ']', '\\']);
        let pair = (from.to_string(), to.to_string());
        if !moves.contains(&pair) {
            moves.push(pair);
        }
    }
    moves
}

const MOVE_FROM: &str = "-A BENTO_REDIRECT -d ";
const MOVE_TO: &str = "--to-destination ";

/// The names this machine's proxy answers that lead to services the
/// worktree at `worktree` moved, leading to the worktree's own.
pub fn worktree_named_routes(worktree: &str) -> Vec<NamedRoute> {
    let moves = moves_in_plan(&crate::stack_files::plan_text(worktree));
    if moves.is_empty() {
        return Vec::new();
    }
    crate::host_names::worktree_routes(&machine_routes(), &moves)
}

/// Every name the running Traefik containers answer, with where it leads:
/// the routes in their files, and those running containers declare in
/// their labels.
pub fn machine_routes() -> Vec<NamedRoute> {
    let mut routes = Vec::new();
    let mut running = Vec::new();
    for container in crate::list() {
        if !container.is_running() {
            continue;
        }
        running.push(container.name.clone());
        if container.image.contains(TRAEFIK_IMAGE) {
            routes.extend(container_routes(&container.name));
        }
    }
    routes.extend(label_routes(&running));
    routes
}

const SERVICE_LABEL: &str = "com.docker.compose.service";
const PROJECT_LABEL: &str = "com.docker.compose.project";

// The routes the labels of `containers` declare, each leading to its
// compose service: one `docker inspect` for all of them.
fn label_routes(containers: &[String]) -> Vec<NamedRoute> {
    if containers.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["inspect", "--format", "{{json .Config.Labels}}"];
    for name in containers {
        args.push(name);
    }
    let Some(inspected) = crate::docker_output(&args) else { return Vec::new() };
    let mut routes = Vec::new();
    for line in inspected.lines() {
        let labels = labels_of(line);
        let label = |key: &str| crate::host_names::label_value(&labels, key).unwrap_or_default().to_string();
        for (host, path, port) in crate::host_names::traefik_label_routes(&labels) {
            routes.push(NamedRoute { host, path, ip: String::new(), port, service: label(SERVICE_LABEL), project: label(PROJECT_LABEL) });
        }
    }
    routes
}

fn labels_of(json: &str) -> Vec<(String, String)> {
    let parsed: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json.trim()).unwrap_or_default();
    let mut labels = Vec::new();
    for (key, value) in parsed {
        let Some(value) = value.as_str() else { continue };
        labels.push((key, value.to_string()));
    }
    labels
}

fn container_routes(name: &str) -> Vec<NamedRoute> {
    let Some(inspected) = crate::docker_output(&["inspect", "--format", "{{json .Args}}|{{json .Mounts}}", name]) else { return Vec::new() };
    let Some((args, mounts)) = inspected.trim().split_once('|') else { return Vec::new() };
    let args: Vec<String> = serde_json::from_str(args).unwrap_or_default();
    let mounts = mounts_of(mounts);
    let static_yaml = static_yaml_of(&args, &mounts);
    let mut routes = Vec::new();
    for path in routes_files(&args, static_yaml.as_deref()) {
        let Some(local) = on_this_machine(&path, &mounts) else { continue };
        for file in yaml_files(&local) {
            let Ok(text) = std::fs::read_to_string(file) else { continue };
            routes.extend(traefik_file_routes(&text));
        }
    }
    routes
}

// The proxy's static configuration, read where it is on this machine.
fn static_yaml_of(args: &[String], mounts: &[Mount]) -> Option<String> {
    let path = static_file(args)?;
    let local = on_this_machine(&path, mounts)?;
    std::fs::read_to_string(local).ok()
}

fn mounts_of(json: &str) -> Vec<Mount> {
    let listed: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    let mut mounts = Vec::new();
    for mount in listed {
        let (Some(source), Some(destination)) = (mount["Source"].as_str(), mount["Destination"].as_str()) else { continue };
        mounts.push(Mount { source: source.to_string(), destination: destination.to_string() });
    }
    mounts
}

const YAML_EXTENSIONS: [&str; 2] = ["yml", "yaml"];

// A routes file, or each YAML file of a routes folder.
fn yaml_files(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let Ok(entries) = std::fs::read_dir(path) else { return Vec::new() };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let file = entry.path();
        let Some(extension) = file.extension() else { continue };
        if YAML_EXTENSIONS.contains(&extension.to_string_lossy().as_ref()) {
            files.push(file);
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        let mut found = Vec::new();
        for arg in list {
            found.push(arg.to_string());
        }
        found
    }

    #[test]
    fn the_addresses_a_plan_moved_are_read_from_its_helpers() {
        let plan = "  bento-redirect-app:\n    command: [\"sh\", \"-c\", \"(iptables -t nat -N BENTO_REDIRECT 2>/dev/null; true) && iptables -t nat -F BENTO_REDIRECT && iptables -t nat -A BENTO_REDIRECT -d 10.189.20.5 -j DNAT --to-destination 10.189.21.5 && iptables -t nat -A BENTO_REDIRECT -d 10.189.20.10 -j DNAT --to-destination 10.189.21.10 && exec sleep infinity\"]\n  bento-redirect-db:\n    command: [\"sh\", \"-c\", \"iptables -t nat -A BENTO_REDIRECT -d 10.189.20.5 -j DNAT --to-destination 10.189.21.5\"]\n";
        assert_eq!(moves_in_plan(plan), [
            ("10.189.20.5".to_string(), "10.189.21.5".to_string()),
            ("10.189.20.10".to_string(), "10.189.21.10".to_string()),
        ]);
        assert!(moves_in_plan("services:\n  web:\n").is_empty());
    }

    #[test]
    fn the_static_file_names_the_routes_file() {
        let started = args(&["--configFile=/etc/traefik/traefik.yml"]);
        assert_eq!(static_file(&started).as_deref(), Some("/etc/traefik/traefik.yml"));
        let static_yaml = "providers:\n  file:\n    filename: /etc/traefik/traefik.yml\n    watch: true\n";
        assert_eq!(routes_files(&started, Some(static_yaml)), ["/etc/traefik/traefik.yml"]);
    }

    #[test]
    fn routes_files_named_in_the_arguments_are_read_too() {
        let started = args(&["--providers.file.filename=/conf/dynamic.yml", "--providers.file.directory=/conf/more"]);
        assert_eq!(routes_files(&started, None), ["/conf/dynamic.yml", "/conf/more"]);
    }

    #[test]
    fn a_path_in_the_container_is_found_through_its_mounts() {
        let mounts = vec![
            Mount { source: "/Users/me/tools/traefik/traefik.yml".into(), destination: "/etc/traefik/traefik.yml".into() },
            Mount { source: "/Users/me/tools/traefik/certs".into(), destination: "/etc/traefik/certs".into() },
        ];
        assert_eq!(on_this_machine("/etc/traefik/traefik.yml", &mounts), Some(PathBuf::from("/Users/me/tools/traefik/traefik.yml")));
        assert_eq!(on_this_machine("/etc/traefik/certs/a.crt", &mounts), Some(PathBuf::from("/Users/me/tools/traefik/certs/a.crt")));
        assert_eq!(on_this_machine("/elsewhere.yml", &mounts), None);
    }
}
