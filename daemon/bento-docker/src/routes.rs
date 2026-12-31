//! How a worktree's web services are reached on the developer's machine, the
//! same shape as the main checkout. Many stacks serve several apps under one
//! address split by path (`/platform/`, `/brand/`, `/api`), and the apps link
//! to each other by those paths; one port per service would break that. The
//! split comes from the most reliable source there is, in this order:
//!
//! 1. the project's routes the user gave Bento;
//! 2. the routes the compose declares (traefik labels);
//! 3. the base path each app announces (its root redirects to `/brand/`);
//! 4. none: one port per service.
//!
//! What no route claims keeps a port of its own.

/// A service port of the worktree, by its own IP, with the base path its app
/// announced (`Some("/")` when served at the root, `None` when unknown).
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub service: String,
    pub ip: String,
    pub port: u16,
    pub announced: Option<String>,
    /// It answered over TLS only (a dev server started with https).
    pub tls: bool,
}

impl Endpoint {
    /// Whether it speaks TLS: it answered so, or its port is a TLS one.
    pub fn speaks_tls(&self) -> bool {
        self.tls || crate::pages::is_tls_port(self.port)
    }
}

/// `prefix` is served by `service` (on `port`, else its first one): one the
/// user saved for the project, or one Bento found.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "WebRoute"))]
pub struct RouteRule {
    pub prefix: String,
    pub service: String,
    #[serde(default)]
    pub port: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteSource {
    Project,
    Compose,
    Announced,
    Ports,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedRoute {
    pub prefix: String,
    pub service: String,
    pub ip: String,
    pub port: u16,
    /// The service speaks TLS: the proxy reaches it over https.
    pub tls: bool,
}

/// One shared address (its path routes and what serves the rest) plus the
/// services that keep a port of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct RoutePlan {
    pub source: RouteSource,
    pub shared: Vec<SharedRoute>,
    pub fallback: Option<Endpoint>,
    pub separate: Vec<Endpoint>,
}

const ROOT: &str = "/";

pub fn plan_routes(endpoints: &[Endpoint], user: &[RouteRule], compose: &[RouteRule]) -> RoutePlan {
    // What goes into the proxy's configuration and its scripts is only ever a
    // plain address and a plain path.
    let mut safe = vec![];
    for endpoint in endpoints {
        if is_safe_ip(&endpoint.ip) {
            safe.push(endpoint.clone());
        }
    }
    let endpoints = &safe[..];
    let (source, rules) = chosen_rules(endpoints, user, compose);
    let mut used = vec![false; endpoints.len()];
    let mut shared = vec![];
    let mut fallback = None;
    for rule in &rules {
        if !is_safe_path(&rule.prefix) {
            continue;
        }
        let Some(index) = endpoint_of(endpoints, rule) else {
            continue;
        };
        let endpoint = &endpoints[index];
        used[index] = true;
        if rule.prefix == ROOT {
            fallback.get_or_insert_with(|| endpoint.clone());
            continue;
        }
        shared.push(SharedRoute {
            prefix: rule.prefix.clone(),
            service: endpoint.service.clone(),
            ip: endpoint.ip.clone(),
            port: endpoint.port,
            tls: endpoint.speaks_tls(),
        });
    }
    let guesses_the_rest = source == RouteSource::Announced && !shared.is_empty();
    if guesses_the_rest {
        fallback = lone_root(endpoints, &mut used);
    }
    if shared.is_empty() && fallback.is_none() {
        return RoutePlan { source: RouteSource::Ports, shared, fallback, separate: endpoints.to_vec() };
    }
    let mut separate = vec![];
    for (index, endpoint) in endpoints.iter().enumerate() {
        if !used[index] {
            separate.push(endpoint.clone());
        }
    }
    RoutePlan { source, shared, fallback, separate }
}

fn chosen_rules(endpoints: &[Endpoint], user: &[RouteRule], compose: &[RouteRule]) -> (RouteSource, Vec<RouteRule>) {
    if !user.is_empty() {
        return (RouteSource::Project, user.to_vec());
    }
    if !compose.is_empty() {
        return (RouteSource::Compose, compose.to_vec());
    }
    let mut announced = vec![];
    for endpoint in endpoints {
        let Some(path) = endpoint.announced.as_deref().filter(|path| *path != ROOT) else {
            continue;
        };
        announced.push(RouteRule { prefix: path.to_string(), service: endpoint.service.clone(), port: Some(endpoint.port) });
    }
    (RouteSource::Announced, announced)
}

fn endpoint_of(endpoints: &[Endpoint], rule: &RouteRule) -> Option<usize> {
    for (index, endpoint) in endpoints.iter().enumerate() {
        let same_service = endpoint.service == rule.service;
        let same_port = rule.port.is_none_or(|port| port == endpoint.port);
        if same_service && same_port {
            return Some(index);
        }
    }
    None
}

// The rest of the shared address goes to the one plain-HTTP service left at
// the root; with none, or several, nothing can be guessed.
fn lone_root(endpoints: &[Endpoint], used: &mut [bool]) -> Option<Endpoint> {
    let mut found: Option<usize> = None;
    for (index, endpoint) in endpoints.iter().enumerate() {
        let candidate = !used[index] && !endpoint.speaks_tls();
        if !candidate {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(index);
    }
    let index = found?;
    used[index] = true;
    Some(endpoints[index].clone())
}

/// The path routes a compose declares with traefik labels, per service:
/// `traefik.http.routers.<r>.rule=PathPrefix(`/brand`)`, with the port of
/// `traefik.http.services.<s>.loadbalancer.server.port` when given.
pub fn compose_rules(content: &str) -> Vec<RouteRule> {
    let mut rules: Vec<RouteRule> = vec![];
    let mut in_services = false;
    let mut service: Option<String> = None;
    let mut first_of_service = 0;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            in_services = trimmed == "services:";
            service = None;
            continue;
        }
        if !in_services {
            continue;
        }
        if indent == 2 {
            service = Some(trimmed.trim_end_matches(':').to_string());
            first_of_service = rules.len();
            continue;
        }
        let Some(name) = service.as_ref() else {
            continue;
        };
        if let Some(prefix) = path_prefix(trimmed) {
            rules.push(RouteRule { prefix, service: name.clone(), port: None });
            continue;
        }
        let Some(port) = balancer_port(trimmed) else {
            continue;
        };
        for rule in &mut rules[first_of_service..] {
            rule.port = Some(port);
        }
    }
    rules
}

fn path_prefix(label: &str) -> Option<String> {
    if !label.contains("traefik.http.routers.") || !label.contains(".rule") {
        return None;
    }
    let after = &label[label.find("PathPrefix(")? + "PathPrefix(".len()..];
    let quote = after.chars().next()?;
    let inner = &after[quote.len_utf8()..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string()).filter(|path| is_safe_path(path))
}

fn balancer_port(label: &str) -> Option<u16> {
    if !label.contains("loadbalancer.server.port") {
        return None;
    }
    let value = label.rsplit(['=', ':']).next()?;
    value.trim().trim_matches(['"', '\'']).parse().ok()
}

/// The base path the service at `ip:port` announced in a probe of its root:
/// `/` when it answers there, the path it redirects to, else nothing. The
/// probe prints each answer line prefixed with `ip:port`.
pub fn announced_path(probe: &str, ip: &str, port: u16) -> Option<String> {
    let (status, location) = answer_of(probe, &format!("{ip}:{port} "));
    if status != 0 {
        return root_path(status, location.as_deref(), ip);
    }
    let (status, location) = answer_of(probe, &format!("{TLS_TAG}{ip}:{port} "));
    root_path(status, location.as_deref(), ip)
}

/// Whether the service at `ip:port` answered the probe over TLS only.
pub fn answers_over_tls(probe: &str, ip: &str, port: u16) -> bool {
    let (plain, _) = answer_of(probe, &format!("{ip}:{port} "));
    let (tls, _) = answer_of(probe, &format!("{TLS_TAG}{ip}:{port} "));
    plain == 0 && tls != 0
}

/// What tags the probe's answers over TLS, before their `ip:port`.
pub const TLS_TAG: &str = "tls ";

// The status and `Location` of the answer lines tagged `tag`.
fn answer_of(probe: &str, tag: &str) -> (u16, Option<String>) {
    let mut status = 0;
    let mut location: Option<String> = None;
    for line in probe.lines() {
        let Some(rest) = line.strip_prefix(tag) else {
            continue;
        };
        let rest = rest.trim();
        if rest.starts_with("HTTP/") {
            status = status_of(rest);
            continue;
        }
        if let Some(value) = rest.strip_prefix("Location:") {
            location = Some(value.trim().to_string());
        }
    }
    (status, location)
}

/// The status code of an HTTP status line (`HTTP/1.1 302 Found` → 302).
pub fn status_of(line: &str) -> u16 {
    let Some(code) = line.split_whitespace().nth(1) else { return 0 };
    code.parse().unwrap_or(0)
}

/// Where the service probed at `probed` keeps its app, from how its root
/// answered: `/` when it serves there, the path it redirects to (an absolute
/// URL's too, while it stays on the service or this machine), else nothing.
pub fn root_path(status: u16, location: Option<&str>, probed: &str) -> Option<String> {
    if status == SERVES {
        return Some(ROOT.to_string());
    }
    if !REDIRECTS.contains(&status) {
        return None;
    }
    let path = path_of_location(location?, probed)?;
    is_safe_path(&path).then_some(path)
}

const SERVES: u16 = 200;
const REDIRECTS: std::ops::Range<u16> = 300..400;

// `/aps/` of `/aps/` or of `https://localhost:20225/aps/`; none when it
// sends the browser off to another site (a login provider, say).
fn path_of_location(location: &str, probed: &str) -> Option<String> {
    if location.starts_with('/') {
        return Some(location.to_string());
    }
    let (_, rest) = location.split_once("://")?;
    let host = bento_core::web_url::host_of(rest);
    if host != probed && !bento_core::local_host::is_local_host(host) {
        return None;
    }
    let slash = rest.find('/')?;
    Some(rest[slash..].to_string())
}

/// A path to route by: absolute, made of URL path characters only — nothing
/// that could close a block of the proxy's configuration.
pub fn is_safe_path(path: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~');
    path.starts_with('/') && path.chars().all(allowed)
}

/// What is wrong with a route the user gives, if anything: `path` (not a
/// plain absolute path) or `service` (none named).
pub fn route_problem(prefix: &str, service: &str) -> Option<&'static str> {
    if !is_safe_path(prefix) {
        return Some("path");
    }
    if service.trim().is_empty() {
        return Some("service");
    }
    None
}

/// An IPv4 or IPv6 address as Docker reports it, and nothing else.
pub fn is_safe_ip(ip: &str) -> bool {
    let allowed = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    !ip.is_empty() && ip.chars().all(allowed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_root_answers_where_its_app_lives() {
        assert_eq!(root_path(200, None, PROBED).as_deref(), Some("/"));
        assert_eq!(root_path(302, Some("/aps/"), PROBED).as_deref(), Some("/aps/"));
        assert_eq!(root_path(301, Some("https://localhost:20225/aps/login"), PROBED).as_deref(), Some("/aps/login"));
        assert_eq!(root_path(303, Some("/x"), PROBED).as_deref(), Some("/x"), "any redirect");
        assert_eq!(root_path(302, Some("/a;b{}"), PROBED), None, "nothing a proxy block could break on");
        assert_eq!(root_path(302, None, PROBED), None);
        assert_eq!(root_path(404, Some("/x"), PROBED), None);
    }

    use super::*;
    use crate::routes_view::routes_view;

    const PROBED: &str = "127.0.0.1";

    fn endpoint(service: &str, ip: &str, port: u16, announced: Option<&str>) -> Endpoint {
        Endpoint { service: service.into(), ip: ip.into(), port, announced: announced.map(String::from), tls: false }
    }

    fn rule(prefix: &str, service: &str) -> RouteRule {
        RouteRule { prefix: prefix.into(), service: service.into(), port: None }
    }

    fn portals() -> Vec<Endpoint> {
        vec![
            endpoint("backend", "10.0.0.20", 80, None),
            endpoint("portal-brand", "10.0.0.31", 3000, Some("/brand/")),
            endpoint("portal-user", "10.0.0.33", 3000, Some("/user/")),
            endpoint("data", "10.0.0.10", 8443, None),
        ]
    }

    const COMPOSE: &str = "services:
  backend:
    labels:
      - \"traefik.http.routers.api.rule=PathPrefix(`/api`)\"
  portal-brand:
    labels:
      traefik.http.routers.brand.rule: \"PathPrefix(`/brand`)\"
      traefik.http.services.brand.loadbalancer.server.port: \"3000\"
  web:
    image: nginx
";

    #[test]
    fn the_compose_traefik_labels_give_each_service_its_path() {
        assert_eq!(
            compose_rules(COMPOSE),
            [
                RouteRule { prefix: "/api".into(), service: "backend".into(), port: None },
                RouteRule { prefix: "/brand".into(), service: "portal-brand".into(), port: Some(3000) },
            ]
        );
    }

    #[test]
    fn apps_announcing_a_base_path_share_one_address_and_the_root_service_takes_the_rest() {
        let plan = plan_routes(&portals(), &[], &[]);
        assert_eq!(plan.source, RouteSource::Announced);
        let prefixes: Vec<&str> = plan.shared.iter().map(|r| r.prefix.as_str()).collect();
        assert_eq!(prefixes, ["/brand/", "/user/"]);
        assert_eq!(plan.fallback.as_ref().map(|f| f.service.as_str()), Some("backend"));
    }

    #[test]
    fn a_service_no_route_claims_keeps_its_own_port() {
        let plan = plan_routes(&portals(), &[], &[]);
        let separate: Vec<&str> = plan.separate.iter().map(|e| e.service.as_str()).collect();
        assert_eq!(separate, ["data"]);
    }

    #[test]
    fn the_compose_routes_win_over_what_apps_announce() {
        let plan = plan_routes(&portals(), &[], &compose_rules(COMPOSE));
        assert_eq!(plan.source, RouteSource::Compose);
        let routes: Vec<(&str, &str)> = plan.shared.iter().map(|r| (r.prefix.as_str(), r.service.as_str())).collect();
        assert_eq!(routes, [("/api", "backend"), ("/brand", "portal-brand")]);
    }

    #[test]
    fn the_users_routes_win_over_everything() {
        let plan = plan_routes(&portals(), &[rule("/", "portal-user")], &compose_rules(COMPOSE));
        assert_eq!(plan.source, RouteSource::Project);
        assert!(plan.shared.is_empty());
        assert_eq!(plan.fallback.as_ref().map(|f| f.service.as_str()), Some("portal-user"));
    }

    #[test]
    fn a_route_to_a_service_that_is_not_running_is_skipped() {
        let plan = plan_routes(&portals(), &[rule("/x/", "gone"), rule("/brand/", "portal-brand")], &[]);
        assert_eq!(plan.shared.len(), 1);
    }

    #[test]
    fn with_no_routes_at_all_every_service_keeps_its_own_port() {
        let services = vec![endpoint("web", "10.0.0.2", 3000, Some("/")), endpoint("api", "10.0.0.3", 8000, None)];
        let plan = plan_routes(&services, &[], &[]);
        assert_eq!(plan.source, RouteSource::Ports);
        assert_eq!(plan.separate.len(), 2);
        assert!(plan.fallback.is_none());
    }

    #[test]
    fn two_root_services_cannot_share_the_rest_so_each_keeps_its_port() {
        let mut services = portals();
        services.push(endpoint("admin", "10.0.0.40", 8080, Some("/")));
        let plan = plan_routes(&services, &[], &[]);
        assert!(plan.fallback.is_none());
        let separate: Vec<&str> = plan.separate.iter().map(|e| e.service.as_str()).collect();
        assert_eq!(separate, ["backend", "data", "admin"]);
    }

    #[test]
    fn the_routes_used_are_shown_with_where_they_came_from() {
        let view = routes_view(&plan_routes(&portals(), &[], &[]));
        assert_eq!(view.source, "apps");
        let routes: Vec<(&str, &str)> = view.routes.iter().map(|r| (r.prefix.as_str(), r.service.as_str())).collect();
        assert_eq!(routes, [("/brand/", "portal-brand"), ("/user/", "portal-user"), ("/", "backend")]);
        assert_eq!(view.separate, ["data"]);
    }

    #[test]
    fn each_source_has_its_name() {
        let user = routes_view(&plan_routes(&portals(), &[rule("/", "backend")], &[]));
        let compose = routes_view(&plan_routes(&portals(), &[], &compose_rules(COMPOSE)));
        let ports = routes_view(&plan_routes(&[endpoint("web", "10.0.0.2", 3000, None)], &[], &[]));
        assert_eq!([user.source, compose.source, ports.source], ["project", "compose", "ports"]);
    }

    #[test]
    fn a_route_the_user_gives_must_be_a_plain_path_to_a_named_service() {
        assert_eq!(route_problem("/brand/", "portal-brand"), None);
        assert_eq!(route_problem("brand", "portal-brand"), Some("path"));
        assert_eq!(route_problem("/a;b", "portal-brand"), Some("path"));
        assert_eq!(route_problem("/brand/", " "), Some("service"));
    }

    #[test]
    fn what_each_app_announces_is_read_from_the_probe() {
        let probe = "10.0.0.31:3000 HTTP/1.1 302 Found\n10.0.0.31:3000   Location: /brand/\n10.0.0.20:80 HTTP/1.1 404 Not Found\n10.0.0.2:3000 HTTP/1.1 200 OK\n";
        assert_eq!(announced_path(probe, "10.0.0.31", 3000), Some("/brand/".into()));
        assert_eq!(announced_path(probe, "10.0.0.2", 3000), Some("/".into()));
        assert_eq!(announced_path(probe, "10.0.0.20", 80), None);
    }

    #[test]
    fn a_path_that_could_break_into_the_proxy_configuration_is_refused() {
        let probe = "10.0.0.31:3000 HTTP/1.1 302 Found\n10.0.0.31:3000 Location: /x { return 200; } location /y/\n";
        assert_eq!(announced_path(probe, "10.0.0.31", 3000), None);
        let compose = "services:\n  web:\n    labels:\n      - \"traefik.http.routers.w.rule=PathPrefix(`/a;b`)\"\n";
        assert!(compose_rules(compose).is_empty());
    }

    #[test]
    fn a_route_to_an_address_that_is_not_an_ip_is_skipped() {
        let endpoints = vec![endpoint("web", "10.0.0.2; rm -rf /", 3000, Some("/web/"))];
        let plan = plan_routes(&endpoints, &[], &[]);
        assert!(plan.shared.is_empty());
        assert!(plan.separate.is_empty());
    }

    #[test]
    fn a_service_answering_only_over_tls_is_marked_and_announces_its_path() {
        let probe = "tls 10.0.0.5:3000 HTTP/1.1 302 Found\ntls 10.0.0.5:3000 Location: /app/\n10.0.0.6:80 HTTP/1.1 200 OK\ntls 10.0.0.6:80 HTTP/1.1 200 OK\n";
        assert!(answers_over_tls(probe, "10.0.0.5", 3000));
        assert_eq!(announced_path(probe, "10.0.0.5", 3000).as_deref(), Some("/app/"));
        assert!(!answers_over_tls(probe, "10.0.0.6", 80), "plain HTTP answered first");
    }

    #[test]
    fn a_tls_service_is_never_put_behind_the_plain_proxy() {
        let mut vite = endpoint("web", "10.0.0.5", 3000, Some("/"));
        vite.tls = true;
        let api = endpoint("api", "10.0.0.6", 8080, Some("/api/"));
        let plan = plan_routes(&[vite, api], &[], &[]);
        assert!(plan.fallback.is_none(), "{plan:?}");
        assert_eq!(plan.separate.len(), 1);
        assert_eq!(plan.separate[0].service, "web");
    }

    #[test]
    fn a_redirect_off_the_service_announces_nothing() {
        let probe = "10.0.0.31:3000 HTTP/1.1 302 Found\n10.0.0.31:3000 Location: https://login.example.com/\n";
        assert_eq!(announced_path(probe, "10.0.0.31", 3000), None);
    }
}
