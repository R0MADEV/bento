//! The pages a task's stack serves right now, read from the ports its running
//! containers publish — no compose parsing, no isolate, nothing started.

use crate::port_probe::ServiceUrl;
use crate::routes::RouteRule;
use crate::routes_view::TaskPages;
use crate::{task_containers, Container};

// Container ports that serve TLS: the page behind them opens over https.
const TLS_PORTS: [u16; 2] = [443, 8443];

// Data stores listen too, but they are not pages to open.
const DATA_STORE_PORTS: [u16; 7] = [3306, 5432, 6379, 26379, 27017, 11211, 5672];

/// Whether a container port can be a page: anything but a data store's.
pub fn is_web_candidate(port: u16) -> bool {
    !DATA_STORE_PORTS.contains(&port)
}

/// Whether a container port is one that serves TLS by convention.
pub fn is_tls_port(port: u16) -> bool {
    TLS_PORTS.contains(&port)
}

/// Host ports a `docker ps` ports column publishes over tcp for a page (no
/// data store), with whether the container serves TLS behind each, e.g.
/// `0.0.0.0:3001->3000/tcp, :::3001->3000/tcp` → `[(3001, false)]`.
fn published_tcp_ports(ports: &str) -> Vec<(u16, bool)> {
    let mut found = vec![];
    for port in crate::ps_ports::ps_ports(ports) {
        let Some(host) = port.host else { continue };
        if port.udp || !is_web_candidate(port.container) {
            continue;
        }
        let entry = (host, is_tls_port(port.container));
        if !found.contains(&entry) {
            found.push(entry);
        }
    }
    found
}

/// `feat-login-web-1` of the task `feat-login` is its `web` service.
pub(crate) fn service_name(container: &str, folder: &str) -> String {
    let own = container.strip_prefix(&format!("{folder}-")).unwrap_or(container);
    let Some((service, replica)) = own.rsplit_once('-') else {
        return own.to_string();
    };
    let is_replica = !replica.is_empty() && replica.chars().all(|c| c.is_ascii_digit());
    if is_replica {
        return service.to_string();
    }
    own.to_string()
}

/// The port a page's URL names (`http://localhost:20110/aps/` → 20110).
pub fn url_port(url: &str) -> Option<u16> {
    let (_, rest) = url.split_once("://")?;
    let place = rest.split(['/', '?', '#']).next()?;
    let (_, port) = place.rsplit_once(':')?;
    port.parse().ok()
}

/// The address of a page published on `host` by a container listening on
/// `container`: TLS ports open over https.
pub fn page_url(host: u16, container: u16) -> String {
    local_url(is_tls_port(container), host)
}

/// This machine's address on `port`, over https when `tls`.
pub fn local_url(tls: bool, port: u16) -> String {
    let scheme = if tls { HTTPS } else { HTTP };
    format!("{scheme}://{LOCALHOST}:{port}")
}

/// What a page is listed as when no service is known for it.
pub fn port_label(port: u16) -> String {
    format!("port {port}")
}

const HTTP: &str = "http";
const HTTPS: &str = "https";
const LOCALHOST: &str = "localhost";

// Bento's own containers in a task (`<folder>-bento-gateway`,
// `<folder>-bento-redirect-*`) serve no page of the project.
pub fn is_bento_helper(container: &str, folder: &str) -> bool {
    container.starts_with(&format!("{folder}-bento-"))
}

pub fn task_pages(path: &str, containers: &[Container]) -> Vec<ServiceUrl> {
    let stack = bento_core::worktree_names::stack_name(path);
    let folder = stack.as_str();
    let mut found: Vec<(u16, bool, String)> = vec![];
    for container in task_containers(path, containers) {
        if !container.is_running() || is_bento_helper(&container.name, folder) {
            continue;
        }
        for (port, tls) in published_tcp_ports(&container.ports) {
            found.push((port, tls, service_name(&container.name, folder)));
        }
    }
    found.sort();
    let mut pages = Vec::with_capacity(found.len());
    for (port, tls, service) in found {
        pages.push(ServiceUrl { service, url: local_url(tls, port) });
    }
    pages
}

/// `url` at the path its server sends the root to (`302 → /aps/`); a root
/// served as is, or a redirect off the site, leaves it as it was.
pub fn with_base(url: &str, base: &str) -> String {
    let is_path = base.starts_with('/') && base != "/";
    if !is_path {
        return url.to_string();
    }
    format!("{}{}", url.trim_end_matches('/'), base)
}

/// The task's pages, each at the path its server opens on: an app living
/// under `/aps/` opens there, not at a root that only redirects. Opening them
/// starts the worktree's gateway when some service publishes no port.
pub fn task_pages_at_their_paths(path: &str, containers: &[Container], user: &[RouteRule]) -> TaskPages {
    crate::gateway_docker::cached_pages(path, containers, user, || {
        let mut pages = task_pages(path, containers);
        // Services that publish nothing (reached through a shared proxy) get
        // their pages through the worktree's gateway.
        let gateway = if opens_gateway(path) {
            crate::gateway_docker::open_gateway(path, containers, user)
        } else {
            crate::gateway_docker::OpenedGateway::default()
        };
        pages.extend(gateway.pages);
        (TaskPages { pages: at_their_paths(pages), routes: gateway.routes }, gateway.starting)
    })
}

/// Whether Bento runs a gateway beside the stack at `path`: only a
/// worktree's. Main's stack is main's, and nothing is run on its network.
pub(crate) fn opens_gateway(path: &str) -> bool {
    crate::isolate::is_linked_worktree(path)
}

/// The pages a worktree run without Docker serves: each port its terminals'
/// processes listen on (`bento_core::listening`) that no container already
/// gives as a page.
pub fn local_pages(existing: &[ServiceUrl], ports: &[u16]) -> Vec<ServiceUrl> {
    let mut pages = Vec::new();
    for &port in ports {
        let is_known = existing.iter().any(|page| url_port(&page.url) == Some(port));
        if is_known {
            continue;
        }
        pages.push(ServiceUrl { service: port_label(port), url: local_url(false, port) });
    }
    pages
}

/// The task's pages with those its terminals serve, each at its path.
pub fn with_local_pages(mut found: TaskPages, ports: &[u16]) -> TaskPages {
    let local = local_pages(&found.pages, ports);
    found.pages.extend(at_their_paths(local));
    found
}

/// Where a service's app lives: what its container's Vite config says,
/// else what its root answers on `host_port` (`routes::root_path`).
pub fn base_path(container: Option<&str>, host_port: u16) -> String {
    if let Some(base) = container.and_then(crate::port_probe::get_vite_base_path) {
        return base;
    }
    crate::port_probe::probe_http_path(host_port)
}

// Every page asks its server at once where its root leads.
fn at_their_paths(pages: Vec<ServiceUrl>) -> Vec<ServiceUrl> {
    std::thread::scope(|scope| {
        let mut handles = vec![];
        for page in pages {
            handles.push(scope.spawn(move || {
                let Some(port) = http_port(&page.url) else {
                    return page;
                };
                let url = with_base(&page.url, &base_path(None, port));
                ServiceUrl { service: page.service, url }
            }));
        }
        let mut found = vec![];
        for handle in handles {
            if let Ok(page) = handle.join() {
                found.push(page);
            }
        }
        found
    })
}

// The probe speaks plain HTTP: https pages keep their root.
fn http_port(url: &str) -> Option<u16> {
    if !url.starts_with(&format!("{HTTP}://")) {
        return None;
    }
    url_port(url)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_worktree_gets_a_gateway_never_main() {
        // Main's stack is main's: asking its pages never runs a container on its network.
        let base = std::env::temp_dir().join(format!("bento-gateway-main-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let worktree = base.join("wt");
        crate::test_support::init_linked_worktree(&worktree);
        let main = base.join("wt-main");
        assert!(super::opens_gateway(worktree.to_str().unwrap()));
        assert!(!super::opens_gateway(main.to_str().unwrap()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_page_s_url_names_its_port() {
        assert_eq!(url_port("http://localhost:20110/aps/"), Some(20110));
        assert_eq!(url_port("https://localhost:20443"), Some(20443));
        assert_eq!(url_port("http://localhost/"), None);
        assert_eq!(url_port("nonsense"), None);
    }

    use super::*;

    fn container(name: &str, state: &str, ports: &str) -> Container {
        Container { name: name.into(), state: state.into(), ports: ports.into(), ..Container::default() }
    }

    #[test]
    fn a_port_the_worktrees_terminals_serve_is_a_page_unless_docker_gives_it() {
        let existing = vec![ServiceUrl { service: "web".into(), url: "http://localhost:20100/aps/".into() }];
        assert_eq!(
            local_pages(&existing, &[5173, 20100]),
            vec![ServiceUrl { service: "port 5173".into(), url: "http://localhost:5173".into() }]
        );
    }

    #[test]
    fn a_running_container_serves_a_page_on_each_published_port() {
        let containers = [container("feat-login-web-1", "running", "0.0.0.0:3001->3000/tcp, :::3001->3000/tcp")];
        let pages = task_pages("/repo/.worktrees/feat-login", &containers);
        assert_eq!(pages, [ServiceUrl { service: "web".into(), url: "http://localhost:3001".into() }]);
    }

    #[test]
    fn every_service_of_the_task_is_listed_in_port_order() {
        let containers = [
            container("feat-login-api-1", "running", "0.0.0.0:3002->8080/tcp"),
            container("feat-login-web-1", "running", "0.0.0.0:3001->3000/tcp"),
        ];
        let pages = task_pages("/repo/.worktrees/feat-login/", &containers);
        let services: Vec<&str> = pages.iter().map(|p| p.service.as_str()).collect();
        assert_eq!(services, ["web", "api"]);
    }

    #[test]
    fn stopped_containers_and_other_tasks_serve_nothing() {
        let containers = [
            container("feat-login-web-1", "exited", "0.0.0.0:3001->3000/tcp"),
            container("feat-other-web-1", "running", "0.0.0.0:3005->3000/tcp"),
        ];
        assert!(task_pages("/repo/.worktrees/feat-login", &containers).is_empty());
    }

    #[test]
    fn a_container_serving_https_inside_opens_over_https() {
        let containers = [container("aps-fpm", "running", "0.0.0.0:8003->443/tcp, [::]:8003->443/tcp")];
        let pages = task_pages("/Users/me/irontec/aps", &containers);
        assert_eq!(pages, [ServiceUrl { service: "fpm".into(), url: "https://localhost:8003".into() }]);
    }

    #[test]
    fn a_page_opens_where_its_server_sends_the_root() {
        assert_eq!(with_base("http://localhost:20225", "/aps/"), "http://localhost:20225/aps/");
    }

    #[test]
    fn a_page_served_at_the_root_keeps_its_address() {
        assert_eq!(with_base("http://localhost:20225", "/"), "http://localhost:20225");
        assert_eq!(with_base("http://localhost:20225", ""), "http://localhost:20225");
    }

    #[test]
    fn a_redirect_to_another_site_is_not_a_base_path() {
        assert_eq!(with_base("http://localhost:20225", "https://login.example.com/"), "http://localhost:20225");
    }

    #[test]
    fn a_page_url_opens_tls_ports_over_https() {
        assert_eq!(page_url(20523, 443), "https://localhost:20523");
        assert_eq!(page_url(20524, 3000), "http://localhost:20524");
    }

    #[test]
    fn bento_helpers_of_the_task_are_not_its_pages() {
        let containers = [container("feat-login-bento-gateway", "running", "127.0.0.1:30601->30601/tcp")];
        assert!(task_pages("/repo/.worktrees/feat-login", &containers).is_empty());
    }

    #[test]
    fn a_published_data_store_is_not_a_page() {
        let containers = [container("feat-login-db", "running", "127.0.0.1:20102->5432/tcp")];
        assert!(task_pages("/repo/.worktrees/feat-login", &containers).is_empty());
    }

    #[test]
    fn ports_only_exposed_or_not_tcp_are_not_pages() {
        let containers = [container("feat-login-db-1", "running", "5432/tcp, 0.0.0.0:5353->53/udp")];
        assert!(task_pages("/repo/.worktrees/feat-login", &containers).is_empty());
    }
}
