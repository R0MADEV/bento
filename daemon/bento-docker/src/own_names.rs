//! The names main is reached by (`auth-nixon.localhost`, answered by a
//! shared proxy outside the project) as a worktree's own addresses. A service
//! told its public address in its environment (`KC_HOSTNAME`, a frontend's
//! base URL) is told, in the worktree's plan, the address its own service
//! has there (`http://localhost:20105`), so what it builds from it (a login
//! redirect, a token's issuer) leads to the worktree in any browser. The
//! project, main and the proxy stay as they are: the plan is Bento's file.

use crate::environment::WorktreePlan;
use crate::host_names::NamedRoute;

/// A name main is reached by, the path it routes, and the worktree's own
/// address for what it leads to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct OwnName {
    pub host: String,
    pub path: String,
    pub own: String,
}

/// The worktree's own address for each named route that leads to a service
/// of main's stack the worktree publishes on this machine.
pub fn own_names(routes: &[NamedRoute], plan: &WorktreePlan, main_project: &str) -> Vec<OwnName> {
    let mut names = Vec::new();
    for route in routes {
        let Some(service) = planned_for(route, plan, main_project) else { continue };
        let Some((host_port, _)) = service.ports.iter().find(|(_, container)| *container == route.port) else { continue };
        names.push(OwnName { host: route.host.clone(), path: route.path.clone(), own: crate::pages::page_url(*host_port, route.port) });
    }
    names
}

// The planned service a route leads to: by its compose service when the
// proxy found it by labels (main's project only), else by main's address.
fn planned_for<'a>(route: &NamedRoute, plan: &'a WorktreePlan, main_project: &str) -> Option<&'a crate::environment::PlannedService> {
    let by_labels = !route.service.is_empty();
    if by_labels && route.project != main_project {
        return None;
    }
    if by_labels {
        return plan.services.iter().find(|service| service.name == route.service);
    }
    for service in &plan.services {
        let had_the_address = service.addresses.iter().any(|address| address.main_ip == route.ip);
        if had_the_address {
            return Some(service);
        }
    }
    None
}

const SCHEMES: [&str; 2] = ["https://", "http://"];
/// What ends an address's host, and its path, inside a variable's value.
const HOST_END: [char; 9] = ['/', '?', '#', ':', ',', ';', ' ', '"', '\''];
const PATH_END: [char; 5] = [',', ';', ' ', '"', '\''];

/// The variables of `environment` whose value is an address of main's names,
/// with the worktree's own address instead.
pub fn renamed(environment: &[(String, String)], names: &[OwnName]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (key, value) in environment {
        let changed = with_own_addresses(value, names);
        if changed != *value {
            found.push((key.clone(), changed));
        }
    }
    found
}

// `value` with each address of a name replaced by its own: the scheme and
// host go, the path stays.
fn with_own_addresses(value: &str, names: &[OwnName]) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some((start, scheme)) = next_address(rest) {
        out.push_str(&rest[..start]);
        let after_scheme = &rest[start + scheme.len()..];
        let host_len = after_scheme.find(HOST_END).unwrap_or(after_scheme.len());
        let host = &after_scheme[..host_len];
        let tail = &after_scheme[host_len..];
        let path_len = if tail.starts_with('/') { tail.find(PATH_END).unwrap_or(tail.len()) } else { 0 };
        let own = own_for(names, host, &tail[..path_len]);
        let names_a_port = tail.starts_with(':');
        match own {
            Some(own) if !names_a_port => out.push_str(own),
            _ => out.push_str(&rest[start..start + scheme.len() + host_len]),
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

// Where the next address starts in `text`, and its scheme.
fn next_address(text: &str) -> Option<(usize, &'static str)> {
    let mut first: Option<(usize, &'static str)> = None;
    for scheme in SCHEMES {
        let Some(at) = text.find(scheme) else { continue };
        if first.is_some_and(|(earlier, _)| earlier <= at) {
            continue;
        }
        first = Some((at, scheme));
    }
    first
}

// The own address of the name of `host` whose path is the longest prefix of
// `path`, as the shared proxy chooses.
fn own_for<'a>(names: &'a [OwnName], host: &str, path: &str) -> Option<&'a str> {
    let mut best: Option<&OwnName> = None;
    for name in names {
        if !name.host.eq_ignore_ascii_case(host) || !path.starts_with(&name.path) {
            continue;
        }
        if best.is_some_and(|chosen| chosen.path.len() >= name.path.len()) {
            continue;
        }
        best = Some(name);
    }
    best.map(|name| name.own.as_str())
}

/// The names some service's environment holds an address of: the ones the
/// plan changes, and so the ones to tell.
pub fn used_names(names: &[OwnName], environments: &[(String, Vec<(String, String)>)]) -> Vec<OwnName> {
    let mut used = Vec::new();
    for name in names {
        let one = std::slice::from_ref(name);
        let is_told = environments.iter().any(|(_, environment)| !renamed(environment, one).is_empty());
        if is_told {
            used.push(name.clone());
        }
    }
    used
}

/// What each service's environment holds apart from main's: its variables
/// holding an address of main's names, given the worktree's own.
pub fn plan_environment(environments: &[(String, Vec<(String, String)>)], names: &[OwnName]) -> Vec<(String, Vec<(String, String)>)> {
    let mut found = Vec::new();
    if names.is_empty() {
        return found;
    }
    for (service, environment) in environments {
        let own = renamed(environment, names);
        if own.is_empty() {
            continue;
        }
        found.push((service.clone(), own));
    }
    found
}

/// The own names a written plan applied (`written`), to show them.
pub fn written_own_names(plan: &str) -> Vec<OwnName> {
    let mut names = Vec::new();
    for line in plan.lines() {
        let Some(entry) = line.strip_prefix(WRITTEN_MARK) else { continue };
        let mut fields = entry.split_whitespace();
        let (Some(host), Some(path), Some(own)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let path = if path == NO_PATH { "" } else { path };
        names.push(OwnName { host: host.to_string(), path: path.to_string(), own: own.to_string() });
    }
    names
}

const WRITTEN_MARK: &str = "# bento-own-name: ";
/// A route for any path, written so the fields keep their places.
const NO_PATH: &str = "*";

/// The lines a plan carries its own names in, read back by
/// `written_own_names`: YAML comments, nothing Compose reads.
pub fn written(names: &[OwnName]) -> String {
    let mut text = String::new();
    for name in names {
        let path = if name.path.is_empty() { NO_PATH } else { name.path.as_str() };
        text.push_str(&format!("{WRITTEN_MARK}{} {path} {}\n", name.host, name.own));
    }
    text
}

/// The worktree's own names as its written plan has them.
pub fn worktree_own_names(worktree: &str) -> Vec<OwnName> {
    written_own_names(&crate::stack_files::plan_text(worktree))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::{Address, PlannedService};

    fn service(name: &str, main_ip: &str, ports: &[(u16, u16)]) -> PlannedService {
        PlannedService {
            name: name.into(),
            container: format!("wt-{name}"),
            ports: ports.to_vec(),
            blocks: Vec::new(),
            addresses: vec![Address { network: "net".into(), main_ip: main_ip.into(), ip: main_ip.replace(".20.", ".21.") }],
        }
    }

    fn plan(services: Vec<PlannedService>) -> WorktreePlan {
        WorktreePlan { services, subnets: Vec::new(), project: None, state: Default::default(), environment: Vec::new(), own_names: Vec::new(), own_proxy: None }
    }

    fn route(host: &str, path: &str, ip: &str, port: u16) -> NamedRoute {
        NamedRoute { host: host.into(), path: path.into(), ip: ip.into(), port, service: String::new(), project: String::new() }
    }

    fn name(host: &str, path: &str, own: &str) -> OwnName {
        OwnName { host: host.into(), path: path.into(), own: own.into() }
    }

    /// konect: Traefik sends auth-nixon.localhost to main's keycloak, which
    /// the worktree publishes on 20105; nothing of the worktree is main's db.
    #[test]
    fn each_name_is_the_worktree_s_own_port_for_its_service() {
        let routes = [
            route("auth-nixon.localhost", "", "10.189.20.5", 8080),
            route("nixon.localhost", "", "10.189.20.10", 3000),
            route("other.localhost", "", "10.0.0.9", 80),
        ];
        let plan = plan(vec![service("keycloak", "10.189.20.5", &[(20105, 8080), (20106, 9000)]), service("app", "10.189.20.10", &[(20110, 3000)])]);
        assert_eq!(
            own_names(&routes, &plan, "konect"),
            [name("auth-nixon.localhost", "", "http://localhost:20105"), name("nixon.localhost", "", "http://localhost:20110")]
        );
    }

    #[test]
    fn a_service_the_worktree_does_not_publish_has_no_own_name() {
        let plan = plan(vec![service("keycloak", "10.189.20.5", &[(20106, 9000)])]);
        assert!(own_names(&[route("auth-nixon.localhost", "", "10.189.20.5", 8080)], &plan, "konect").is_empty());
    }

    #[test]
    fn a_variable_holding_main_s_address_holds_the_worktree_s() {
        let names = [name("auth-nixon.localhost", "", "http://localhost:20105"), name("nixon.localhost", "", "http://localhost:20110")];
        let environment = [
            ("KC_HOSTNAME".to_string(), "https://auth-nixon.localhost".to_string()),
            ("ISSUER".to_string(), "https://auth-nixon.localhost/realms/nixon".to_string()),
            ("FRONTEND_BASE_URL".to_string(), "https://nixon.localhost".to_string()),
            ("CORS".to_string(), "https://nixon.localhost,http://nixon.localhost/x".to_string()),
            ("ELSEWHERE".to_string(), "https://nixon.localhost.example.com".to_string()),
            ("INTERNAL".to_string(), "http://keycloak:8080".to_string()),
        ];
        assert_eq!(
            renamed(&environment, &names),
            [
                ("KC_HOSTNAME".to_string(), "http://localhost:20105".to_string()),
                ("ISSUER".to_string(), "http://localhost:20105/realms/nixon".to_string()),
                ("FRONTEND_BASE_URL".to_string(), "http://localhost:20110".to_string()),
                ("CORS".to_string(), "http://localhost:20110,http://localhost:20110/x".to_string()),
            ]
        );
    }

    #[test]
    fn a_written_plan_says_the_own_names_it_applied() {
        let names = [name("auth-nixon.localhost", "", "http://localhost:20105"), name("aps.localhost", "/aps/api", "http://localhost:20226")];
        let plan = format!("{}services:\n  app:\n    container_name: wt-app\n", written(&names));
        assert!(plan.starts_with('#'), "comments Compose skips: {plan}");
        assert_eq!(written_own_names(&plan), names);
        assert!(written_own_names("services:\n").is_empty());
    }

    /// A shared Traefik that finds main's services by their labels: a name
    /// leads to a compose service of main's project, whatever its address.
    #[test]
    fn a_name_found_by_labels_is_the_worktree_s_same_service() {
        let plan = plan(vec![PlannedService { name: "web".into(), container: "wt-web".into(), ports: vec![(20301, 8080)], blocks: Vec::new(), addresses: Vec::new() }]);
        let labelled = |project: &str| NamedRoute { host: "shop.localhost".into(), path: String::new(), ip: String::new(), port: 8080, service: "web".into(), project: project.into() };
        assert_eq!(own_names(&[labelled("shop")], &plan, "shop"), [name("shop.localhost", "", "http://localhost:20301")]);
        assert!(own_names(&[labelled("other-project")], &plan, "shop").is_empty(), "another project's `web` is not this one's");
    }

    #[test]
    fn only_the_names_a_service_is_told_are_the_ones_to_tell() {
        let names = [name("auth-nixon.localhost", "", "http://localhost:20105"), name("nixon.localhost", "", "http://localhost:20110")];
        let environments = vec![("app".to_string(), vec![("KC".to_string(), "https://auth-nixon.localhost".to_string())])];
        assert_eq!(used_names(&names, &environments), [names[0].clone()]);
    }

    /// aps.localhost as Traefik splits it: `/aps/api` its backend, `/aps` its portal.
    #[test]
    fn an_address_goes_to_the_service_of_the_longest_prefix_of_its_path() {
        let names = [name("aps.localhost", "/aps", "http://localhost:20225"), name("aps.localhost", "/aps/api", "http://localhost:20226")];
        let environment = [
            ("API".to_string(), "https://aps.localhost/aps/api/v1".to_string()),
            ("PORTAL".to_string(), "https://aps.localhost/aps/".to_string()),
            ("ROOT".to_string(), "https://aps.localhost".to_string()),
        ];
        assert_eq!(
            renamed(&environment, &names),
            [("API".to_string(), "http://localhost:20226/aps/api/v1".to_string()), ("PORTAL".to_string(), "http://localhost:20225/aps/".to_string())]
        );
    }
}
