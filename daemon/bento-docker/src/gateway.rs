//! A worktree's web services as pages on the developer's machine, for stacks
//! that publish nothing and are reached through a shared proxy by internal IP
//! (a team's traefik routing `provider.localhost/platform` to
//! `10.189.4.30:3000`). The proxy only knows the main stack; the worktree's
//! IPs are not reachable from the host. A small Bento gateway container joins
//! the worktree's network and gives it the same shape as the main checkout:
//! one address split by path where the stack shares one (`routes.rs` decides
//! which), and a port of its own for every other service — nothing in the
//! project or the team's proxy changes.

use crate::isolate_ports::pick_host_ports;
use crate::port_probe::{stable_port_offset, ServiceUrl};
use crate::routes::{Endpoint, RoutePlan, TLS_TAG};
#[cfg(test)]
use crate::routes::{RouteSource, SharedRoute};
use crate::tools_image::TOOLS_IMAGE;

const LISTEN: &str = "0A";
const LOOPBACK_V4: &str = "0100007F";
const LOOPBACK_V6: &str = "00000000000000000000000001000000";
// Kernel-assigned ports (HMR sockets and the like) are not services.
const FIRST_EPHEMERAL: u16 = 32768;

/// The ports a container listens on for its network, from its
/// `/proc/net/tcp` and `/proc/net/tcp6`; loopback-only listeners are not
/// reachable from the gateway, so they are left out.
pub fn listening_ports(proc_tables: &[&str]) -> Vec<u16> {
    let mut ports: Vec<u16> = vec![];
    for table in proc_tables {
        for line in table.lines().skip(1) {
            let mut columns = line.split_whitespace();
            let Some(local) = columns.nth(1) else {
                continue;
            };
            let Some(state) = columns.nth(1) else {
                continue;
            };
            if state != LISTEN {
                continue;
            }
            let Some((address, port_hex)) = local.rsplit_once(':') else {
                continue;
            };
            if address == LOOPBACK_V4 || address == LOOPBACK_V6 {
                continue;
            }
            let Ok(port) = u16::from_str_radix(port_hex, 16) else {
                continue;
            };
            let is_service = port > 0 && port < FIRST_EPHEMERAL;
            if is_service && !ports.contains(&port) {
                ports.push(port);
            }
        }
    }
    ports.sort_unstable();
    ports
}

pub use crate::pages::is_web_candidate;

/// Where a worktree's gateway ports start: its own range, the same every time.
pub fn gateway_base(worktree_path: &str) -> u16 {
    crate::port_probe::GATEWAY_PORT_BASE + stable_port_offset(worktree_path) * crate::port_probe::SLOT_WIDTH
}

/// The loopback ports of a gateway: the shared address, if the plan has one,
/// and `(host, ip, port, service)` for every service keeping its own.
#[derive(Clone, Debug, PartialEq)]
pub struct GatewayLayout {
    pub shared: Option<u16>,
    pub separate: Vec<(u16, String, u16, String)>,
}

pub fn gateway_layout(plan: &RoutePlan, base: u16, busy: impl Fn(u16) -> bool, taken: &mut Vec<u16>) -> GatewayLayout {
    let has_shared = !plan.shared.is_empty() || plan.fallback.is_some();
    let mut shared = None;
    if has_shared {
        let picked = pick_host_ports(&[0], base, &[], &busy, taken);
        shared = picked.first().map(|(host, _)| *host);
    }
    let mut separate = vec![];
    for endpoint in &plan.separate {
        let picked = pick_host_ports(&[endpoint.port], base, &[], &busy, taken);
        for (host, port) in picked {
            separate.push((host, endpoint.ip.clone(), port, endpoint.service.clone()));
        }
    }
    GatewayLayout { shared, separate }
}

/// The proxy of the shared address: each path to its service, the rest to the
/// service at the root (or not found), websockets and the browser's host kept.
pub fn nginx_conf(listen: u16, plan: &RoutePlan) -> String {
    let mut conf = String::from(
        "map $http_upgrade $bento_connection {\n  default upgrade;\n  '' close;\n}\n\nserver {\n",
    );
    conf.push_str(&format!("  listen {listen};\n"));
    for route in &plan.shared {
        conf.push_str(&location(&route.prefix, &upstream(route.tls, &route.ip, route.port)));
    }
    match &plan.fallback {
        Some(root) => conf.push_str(&location("/", &upstream(root.speaks_tls(), &root.ip, root.port))),
        None => conf.push_str("  location / {\n    return 404;\n  }\n"),
    }
    conf.push_str("}\n");
    conf
}

// The address the proxy reaches a service on, over https when it speaks TLS.
fn upstream(tls: bool, ip: &str, port: u16) -> String {
    let scheme = if tls { "https" } else { "http" };
    format!("{scheme}://{ip}:{port}")
}

fn location(prefix: &str, upstream: &str) -> String {
    format!(
        "  location {prefix} {{\n    proxy_pass {upstream};\n    proxy_http_version 1.1;\n    proxy_set_header Upgrade $http_upgrade;\n    proxy_set_header Connection $bento_connection;\n    proxy_set_header Host $http_host;\n  }}\n"
    )
}

/// `docker run` arguments for the gateway: on the worktree's network, every
/// port on loopback only; nginx for the shared address, socat for the rest.
/// `ip` is its own address on that network, when the network has a fixed
/// subnet: one Docker picks could be a stopped service's fixed one.
pub fn gateway_run_args(name: &str, network: &str, ip: Option<&str>, layout: &GatewayLayout, plan: &RoutePlan) -> Vec<String> {
    let mut args: Vec<String> = vec![];
    for arg in ["run", "-d", "--name", name, "--network", network, "--restart", "unless-stopped"] {
        args.push(arg.to_string());
    }
    if let Some(ip) = ip {
        args.push("--ip".into());
        args.push(ip.to_string());
    }
    let mut script = String::new();
    if let Some(shared) = layout.shared {
        args.push("-p".into());
        args.push(format!("127.0.0.1:{shared}:{shared}"));
        args.push("-e".into());
        args.push(format!("BENTO_NGINX_CONF={}", nginx_conf(shared, plan)));
        script.push_str("mkdir -p /run/nginx && printf '%s' \"$BENTO_NGINX_CONF\" > /etc/nginx/http.d/default.conf && nginx && ");
    }
    for (host, ip, port, _) in &layout.separate {
        args.push("-p".into());
        args.push(format!("127.0.0.1:{host}:{host}"));
        script.push_str(&format!("socat TCP-LISTEN:{host},fork,reuseaddr TCP:{ip}:{port} & "));
    }
    script.push_str("sleep infinity & wait");
    for arg in [TOOLS_IMAGE, "sh", "-c"] {
        args.push(arg.to_string());
    }
    args.push(script);
    args
}

pub fn gateway_pages(layout: &GatewayLayout, plan: &RoutePlan) -> Vec<ServiceUrl> {
    let mut pages = vec![];
    if let Some(shared) = layout.shared {
        for route in &plan.shared {
            pages.push(ServiceUrl { service: route.service.clone(), url: format!("{}{}", crate::pages::local_url(false, shared), route.prefix) });
        }
        if let Some(root) = &plan.fallback {
            pages.push(ServiceUrl { service: root.service.clone(), url: format!("{}/", crate::pages::local_url(false, shared)) });
        }
    }
    for (host, ip, port, service) in &layout.separate {
        let tls = separate_speaks_tls(plan, ip, *port);
        pages.push(ServiceUrl { service: service.clone(), url: crate::pages::local_url(tls, *host) });
    }
    pages
}

// Whether the separate service at `ip:port` speaks TLS.
fn separate_speaks_tls(plan: &RoutePlan, ip: &str, port: u16) -> bool {
    for endpoint in &plan.separate {
        if endpoint.ip == ip && endpoint.port == port {
            return endpoint.speaks_tls();
        }
    }
    crate::pages::is_tls_port(port)
}

// Seconds the TLS probe waits for an answer.
const TLS_PROBE_WAIT: u8 = 2;

/// One shell run asking every service its root at once, each answer line
/// tagged with `ip:port` so `routes::announced_path` can read it.
pub fn probe_script(endpoints: &[Endpoint]) -> String {
    let mut script = String::new();
    for endpoint in endpoints {
        let target = format!("{}:{}", endpoint.ip, endpoint.port);
        script.push_str(&format!(
            "(printf 'GET / HTTP/1.0\\r\\nHost: {target}\\r\\n\\r\\n' | nc -w 3 {} {} | head -20 | sed 's|^|{target} |') & ",
            endpoint.ip, endpoint.port
        ));
        // The same over TLS, for a dev server started with https; its input
        // stays open until the answer is back.
        script.push_str(&format!(
            "((printf 'GET / HTTP/1.0\\r\\nHost: {target}\\r\\n\\r\\n'; sleep {TLS_PROBE_WAIT}) | socat -T{TLS_PROBE_WAIT} - OPENSSL:{target},verify=0,snihost=localhost 2>/dev/null | head -20 | sed 's|^|{TLS_TAG}{target} |') & "
        ));
    }
    script.push_str("wait");
    script
}

/// Host ports a container publishes, from its `docker ps` ports column,
/// ranges included (`127.0.0.1:33100-33102->...`).
pub fn published_host_ports(ports: &str) -> Vec<u16> {
    let mut found = vec![];
    for port in crate::ps_ports::ps_ports(ports) {
        let Some(host) = port.host else { continue };
        if !found.contains(&host) {
            found.push(host);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROC_TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1 0000000000000000 100 0 0 10 0
   1: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 2 1 0000000000000000 100 0 0 10 0
   2: 1E06BD0A:0BB8 0A06BD0A:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 3 1 0000000000000000 100 0 0 10 0
   3: 00000000:9C41 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4 1 0000000000000000 100 0 0 10 0
";
    const PROC_TCP6: &str = "  sl  local_address                         remote_address                        st
   0: 00000000000000000000000000000000:0050 00000000000000000000000000000000:0000 0A 00000000:00000000
   1: 00000000000000000000000001000000:1F91 00000000000000000000000000000000:0000 0A 00000000:00000000
   2: 00000000000000000000000000000000:0BB8 00000000000000000000000000000000:0000 0A 00000000:00000000
";

    #[test]
    fn a_service_listens_on_every_port_open_to_its_network() {
        assert_eq!(listening_ports(&[PROC_TCP, PROC_TCP6]), [80, 3000]);
    }

    #[test]
    fn ports_bound_to_the_container_loopback_are_not_reachable_so_not_listed() {
        let ports = listening_ports(&[PROC_TCP, PROC_TCP6]);
        assert!(!ports.contains(&8080));
        assert!(!ports.contains(&8081));
    }

    #[test]
    fn data_stores_are_not_pages() {
        for port in [3306, 5432, 6379, 26379, 27017] {
            assert!(!is_web_candidate(port), "{port}");
        }
        assert!(is_web_candidate(3000));
        assert!(is_web_candidate(80));
    }

    #[test]
    fn each_worktree_gets_its_own_stable_range_of_gateway_ports() {
        assert_eq!(gateway_base("/w/feat-a"), gateway_base("/w/feat-a"));
        assert_ne!(gateway_base("/w/feat-a"), gateway_base("/w/feat-b"));
        assert!(gateway_base("/w/feat-a") >= 30100);
    }

    fn plan() -> RoutePlan {
        RoutePlan {
            source: RouteSource::Announced,
            shared: vec![
                SharedRoute { prefix: "/brand/".into(), service: "portal-brand".into(), ip: "10.0.0.31".into(), port: 3000, tls: false },
                SharedRoute { prefix: "/user/".into(), service: "portal-user".into(), ip: "10.0.0.33".into(), port: 3000, tls: false },
            ],
            fallback: Some(Endpoint { service: "backend".into(), ip: "10.0.0.20".into(), port: 80, announced: None, tls: false }),
            separate: vec![Endpoint { service: "backend".into(), ip: "10.0.0.20".into(), port: 443, announced: None, tls: false }],
        }
    }

    #[test]
    fn the_shared_address_and_each_separate_service_get_a_free_loopback_port() {
        let mut taken = vec![];
        let layout = gateway_layout(&plan(), 30600, |port| port == 30600, &mut taken);
        assert_eq!(layout.shared, Some(30601));
        assert_eq!(layout.separate, [(30602, "10.0.0.20".to_string(), 443, "backend".to_string())]);
    }

    #[test]
    fn a_plan_with_nothing_shared_needs_no_shared_port() {
        let ports_only = RoutePlan { source: RouteSource::Ports, shared: vec![], fallback: None, separate: plan().separate };
        let layout = gateway_layout(&ports_only, 30600, |_| false, &mut vec![]);
        assert_eq!(layout.shared, None);
    }

    #[test]
    fn the_proxy_sends_each_path_to_its_service_and_the_rest_to_the_root_one() {
        let conf = nginx_conf(30601, &plan());
        assert!(conf.contains("listen 30601;"));
        assert!(conf.contains("location /brand/ {\n    proxy_pass http://10.0.0.31:3000;"));
        assert!(conf.contains("location /user/ {\n    proxy_pass http://10.0.0.33:3000;"));
        assert!(conf.contains("location / {\n    proxy_pass http://10.0.0.20:80;"));
    }

    #[test]
    fn the_proxy_keeps_websockets_and_the_host_the_browser_asked_for() {
        let conf = nginx_conf(30601, &plan());
        assert!(conf.contains("proxy_set_header Upgrade $http_upgrade;"));
        assert!(conf.contains("proxy_set_header Connection $bento_connection;"));
        assert!(conf.contains("proxy_set_header Host $http_host;"));
    }

    #[test]
    fn without_a_root_service_the_rest_of_the_address_is_not_found() {
        let mut no_root = plan();
        no_root.fallback = None;
        assert!(nginx_conf(30601, &no_root).contains("location / {\n    return 404;"));
    }

    #[test]
    fn the_gateway_joins_the_worktree_network_and_publishes_on_loopback_only() {
        let layout = GatewayLayout { shared: Some(30601), separate: vec![(30602, "10.0.0.20".into(), 443, "backend".into())] };
        let args = gateway_run_args("wt-bento-gateway", "wt_network", None, &layout, &plan());
        let joined = args.join(" ");
        assert!(!joined.contains("--ip"), "Docker's pick on a network without a fixed subnet");
        assert!(joined.starts_with("run -d --name wt-bento-gateway --network wt_network"));
        assert!(joined.contains("-p 127.0.0.1:30601:30601"));
        assert!(joined.contains("-p 127.0.0.1:30602:30602"));
        assert!(joined.contains("socat TCP-LISTEN:30602,fork,reuseaddr TCP:10.0.0.20:443"));
        assert!(joined.contains("nginx"));
    }

    /// konect: the gateway took 10.189.21.4 while rustfs-setup, a one-shot
    /// service with that fixed address, was stopped; it could not start again.
    #[test]
    fn on_a_fixed_subnet_the_gateway_has_its_own_address() {
        let layout = GatewayLayout { shared: None, separate: vec![(30602, "10.189.21.5".into(), 8080, "keycloak".into())] };
        let args = gateway_run_args("wt-bento-gateway", "wt_network", Some("10.189.21.254"), &layout, &plan());
        assert!(args.join(" ").contains(" --network wt_network --restart unless-stopped --ip 10.189.21.254 "), "{args:?}");
    }

    #[test]
    fn every_shared_path_and_separate_service_is_a_page() {
        let layout = GatewayLayout { shared: Some(30601), separate: vec![(30602, "10.0.0.20".into(), 443, "backend".into())] };
        let pages = gateway_pages(&layout, &plan());
        let urls: Vec<(&str, &str)> = pages.iter().map(|p| (p.service.as_str(), p.url.as_str())).collect();
        assert_eq!(
            urls,
            [
                ("portal-brand", "http://localhost:30601/brand/"),
                ("portal-user", "http://localhost:30601/user/"),
                ("backend", "http://localhost:30601/"),
                ("backend", "https://localhost:30602"),
            ]
        );
    }

    #[test]
    fn a_running_gateways_ports_are_read_ranges_included() {
        assert_eq!(published_host_ports("127.0.0.1:33100-33102->33100-33102/tcp"), [33100, 33101, 33102]);
        assert_eq!(published_host_ports("127.0.0.1:30601->30601/tcp, 127.0.0.1:30605->30605/tcp"), [30601, 30605]);
        assert!(published_host_ports("").is_empty());
    }

    #[test]
    fn the_probe_asks_every_service_its_root_at_once_and_tags_each_answer() {
        let endpoints = vec![
            Endpoint { service: "a".into(), ip: "10.0.0.2".into(), port: 3000, announced: None, tls: false },
            Endpoint { service: "b".into(), ip: "10.0.0.3".into(), port: 80, announced: None, tls: false },
        ];
        let script = probe_script(&endpoints);
        assert!(script.contains("nc -w 3 10.0.0.2 3000"));
        assert!(script.contains("sed 's|^|10.0.0.3:80 |'"));
        assert!(script.contains("OPENSSL:10.0.0.2:3000,verify=0"), "a service may answer over TLS only");
        assert!(script.contains("sed 's|^|tls 10.0.0.2:3000 |'"));
        assert!(script.trim_end().ends_with("wait"));
    }

    #[test]
    fn a_service_answering_over_tls_opens_over_https_and_is_proxied_so() {
        let mut tls_plan = plan();
        tls_plan.shared[0].tls = true;
        tls_plan.separate[0].port = 3000;
        tls_plan.separate[0].tls = true;
        assert!(nginx_conf(30601, &tls_plan).contains("location /brand/ {\n    proxy_pass https://10.0.0.31:3000;"));
        let layout = GatewayLayout { shared: None, separate: vec![(30602, "10.0.0.20".into(), 3000, "backend".into())] };
        let pages = gateway_pages(&layout, &tls_plan);
        assert_eq!(pages[0].url, "https://localhost:30602");
    }
}
