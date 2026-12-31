//! The names a project's pages are reached by (`auth-nixon.localhost`,
//! `aps.localhost`) and where they lead: the proxy on this machine that
//! answers them (Traefik here; its routes file) sends each to an address of
//! main's stack. A worktree's own browser takes those names to the worktree's
//! services instead, the same offset on its own subnet, without touching the
//! proxy, the project or main.

use yaml_rust::{Yaml, YamlLoader};

/// The ports a URL without one is served on.
const HTTP_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;
/// What follows a service's name when the router names its provider.
const PROVIDER_MARK: char = '@';
const HOST_RULE: &str = "Host(";
const PATH_RULE: &str = "PathPrefix(";

/// A name the machine's proxy answers, and the address it sends it to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NamedRoute {
    pub host: String,
    /// The path the rule asks for (`/aps/api`); empty for any.
    pub path: String,
    pub ip: String,
    pub port: u16,
    /// The compose service and project it leads to, when the proxy found it
    /// by their labels; empty for an address in a file.
    pub service: String,
    pub project: String,
}

/// The routes of a Traefik dynamic configuration file (`http.routers` with a
/// `Host(...)` rule, their `http.services` servers).
pub fn traefik_file_routes(yaml: &str) -> Vec<NamedRoute> {
    let Ok(documents) = YamlLoader::load_from_str(yaml) else { return Vec::new() };
    let Some(root) = documents.first() else { return Vec::new() };
    let http = &root["http"];
    let Some(routers) = http["routers"].as_hash() else { return Vec::new() };
    let mut routes = Vec::new();
    for (_, router) in routers {
        let Some(rule) = router["rule"].as_str() else { continue };
        let Some(service) = router["service"].as_str() else { continue };
        let service = service.split(PROVIDER_MARK).next().unwrap_or(service);
        let Some((ip, port)) = first_server(&http["services"][service]) else { continue };
        let path = path_of(rule);
        for host in hosts_of(rule) {
            routes.push(NamedRoute { host, path: path.clone(), ip: ip.clone(), port, service: String::new(), project: String::new() });
        }
    }
    routes
}

// The address of a service's first server (`http://10.189.20.5:8080`).
fn first_server(service: &Yaml) -> Option<(String, u16)> {
    let servers = service["loadBalancer"]["servers"].as_vec()?;
    let url = servers.first()?["url"].as_str()?;
    address_of(url)
}

fn address_of(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split('/').next()?;
    let default = match scheme {
        "https" => HTTPS_PORT,
        _ => HTTP_PORT,
    };
    match authority.rsplit_once(':') {
        Some((ip, port)) => Some((ip.to_string(), port.parse().ok()?)),
        None => Some((authority.to_string(), default)),
    }
}

// The prefix of a rule's `PathPrefix(...)`, empty when it asks for none.
pub(crate) fn path_of(rule: &str) -> String {
    let Some(start) = rule.find(PATH_RULE) else { return String::new() };
    let after = &rule[start + PATH_RULE.len()..];
    let Some(end) = after.find(')') else { return String::new() };
    let first = after[..end].split(',').next().unwrap_or("");
    first.trim().trim_matches(['`', '"', '\'']).to_string()
}

// The names of every `Host(...)` of a rule, quoted with backticks or quotes.
pub(crate) fn hosts_of(rule: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    let mut rest = rule;
    while let Some(start) = rest.find(HOST_RULE) {
        let after = &rest[start + HOST_RULE.len()..];
        let Some(end) = after.find(')') else { break };
        for name in after[..end].split(',') {
            let name = name.trim().trim_matches(['`', '"', '\'']);
            if !name.is_empty() {
                hosts.push(name.to_string());
            }
        }
        rest = &after[end..];
    }
    hosts
}

/// `(host, path, port)` of each router a container's Traefik labels declare
/// (`traefik.http.routers.<r>.rule`), its port the one its service's load
/// balancer names. None when the labels turn Traefik off for it.
pub fn traefik_label_routes(labels: &[(String, String)]) -> Vec<(String, String, u16)> {
    let value = |key: &str| label_value(labels, key);
    if value(ENABLE_LABEL) == Some(DISABLED) {
        return Vec::new();
    }
    let mut service_ports: Vec<(&str, u16)> = Vec::new();
    for (label, text) in labels {
        let Some(service) = label.strip_prefix(SERVICES_PREFIX).and_then(|rest| rest.strip_suffix(PORT_SUFFIX)) else { continue };
        let Ok(port) = text.parse() else { continue };
        service_ports.push((service, port));
    }
    let mut routes = Vec::new();
    for (label, rule) in labels {
        let Some(router) = label.strip_prefix(ROUTERS_PREFIX).and_then(|rest| rest.strip_suffix(RULE_SUFFIX)) else { continue };
        let Some(port) = router_port(&value(&format!("{ROUTERS_PREFIX}{router}{SERVICE_SUFFIX}")), &service_ports) else { continue };
        let path = path_of(rule);
        for host in hosts_of(rule) {
            routes.push((host, path.clone(), port));
        }
    }
    routes
}

const ENABLE_LABEL: &str = "traefik.enable";
const DISABLED: &str = "false";

/// The value of the label `key`, when the container has it.
pub fn label_value<'a>(labels: &'a [(String, String)], key: &str) -> Option<&'a str> {
    for (label, value) in labels {
        if label == key {
            return Some(value);
        }
    }
    None
}
const ROUTERS_PREFIX: &str = "traefik.http.routers.";
const SERVICES_PREFIX: &str = "traefik.http.services.";
const RULE_SUFFIX: &str = ".rule";
const SERVICE_SUFFIX: &str = ".service";
const PORT_SUFFIX: &str = ".loadbalancer.server.port";

fn port_of_service(service_ports: &[(&str, u16)], name: &str) -> Option<u16> {
    for (service, port) in service_ports {
        if *service == name {
            return Some(*port);
        }
    }
    None
}

// The port of the service a router names, or of the container's one service.
fn router_port(named: &Option<&str>, service_ports: &[(&str, u16)]) -> Option<u16> {
    if let Some(name) = named {
        let name = name.split(PROVIDER_MARK).next().unwrap_or(name);
        return port_of_service(service_ports, name);
    }
    match service_ports {
        [(_, port)] => Some(*port),
        _ => None,
    }
}

/// The routes that lead to an address main's stack had and this worktree
/// moved (`(main ip, worktree ip)`), now leading to the worktree's.
pub fn worktree_routes(routes: &[NamedRoute], moves: &[(String, String)]) -> Vec<NamedRoute> {
    let mut found = Vec::new();
    for route in routes {
        let Some((_, own)) = moves.iter().find(|(main, _)| main == &route.ip) else { continue };
        found.push(NamedRoute { ip: own.clone(), ..route.clone() });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the shared Traefik of the team's tools has them.
    const TRAEFIK: &str = r#"
entryPoints:
  websec:
    address: ":443"
http:
  routers:
    nixon:
      rule: "Host(`nixon.localhost`)"
      entryPoints:
        - websec
      service: nixon
    nixon-keycloak:
      rule: "Host(`auth-nixon.localhost`)"
      service: nixon-keycloak@file
    two-names:
      rule: "Host(`a.localhost`, `b.localhost`) && PathPrefix(`/x`)"
      service: other
  services:
    nixon:
      loadBalancer:
        servers:
          - url: "http://10.189.20.10:3000"
    nixon-keycloak:
      loadBalancer:
        servers:
          - url: "http://10.189.20.5:8080"
    other:
      loadBalancer:
        servers:
          - url: "https://10.0.0.9"
"#;

    fn route(host: &str, ip: &str, port: u16) -> NamedRoute {
        NamedRoute { host: host.into(), path: String::new(), ip: ip.into(), port, service: String::new(), project: String::new() }
    }

    #[test]
    fn each_name_is_read_with_the_address_its_service_leads_to() {
        let routes = traefik_file_routes(TRAEFIK);
        assert!(routes.contains(&route("nixon.localhost", "10.189.20.10", 3000)), "{routes:?}");
        assert!(routes.contains(&route("auth-nixon.localhost", "10.189.20.5", 8080)), "{routes:?}");
        let with_path = |host: &str| NamedRoute { path: "/x".into(), ..route(host, "10.0.0.9", 443) };
        assert!(routes.contains(&with_path("a.localhost")), "{routes:?}");
        assert!(routes.contains(&with_path("b.localhost")), "{routes:?}");
    }

    fn labels(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (key, value) in pairs {
            found.push((key.to_string(), value.to_string()));
        }
        found
    }

    #[test]
    fn a_container_s_labels_say_its_names_and_port() {
        let routes = traefik_label_routes(&labels(&[
            ("traefik.enable", "true"),
            ("traefik.http.routers.web.rule", "Host(`shop.localhost`) && PathPrefix(`/app`)"),
            ("traefik.http.routers.web.service", "web-svc"),
            ("traefik.http.services.web-svc.loadbalancer.server.port", "8080"),
            ("traefik.http.routers.admin.rule", "Host(`admin.localhost`)"),
            ("com.docker.compose.service", "web"),
        ]));
        assert!(routes.contains(&("shop.localhost".to_string(), "/app".to_string(), 8080)), "{routes:?}");
        assert!(routes.contains(&("admin.localhost".to_string(), String::new(), 8080)), "the one service of the container: {routes:?}");
    }

    #[test]
    fn labels_turning_traefik_off_or_naming_no_port_lead_nowhere() {
        assert!(traefik_label_routes(&labels(&[("traefik.enable", "false"), ("traefik.http.routers.a.rule", "Host(`a.localhost`)"), ("traefik.http.services.a.loadbalancer.server.port", "80")])).is_empty());
        assert!(traefik_label_routes(&labels(&[("traefik.http.routers.a.rule", "Host(`a.localhost`)")])).is_empty());
    }

    #[test]
    fn a_file_without_routes_has_none() {
        assert!(traefik_file_routes("log:\n  level: DEBUG\n").is_empty());
        assert!(traefik_file_routes("not: [yaml").is_empty());
    }

    #[test]
    fn only_names_leading_to_main_s_moved_services_go_to_the_worktree() {
        let routes = traefik_file_routes(TRAEFIK);
        let moves = vec![("10.189.20.5".to_string(), "10.189.21.5".to_string())];
        assert_eq!(worktree_routes(&routes, &moves), [route("auth-nixon.localhost", "10.189.21.5", 8080)]);
    }
}
