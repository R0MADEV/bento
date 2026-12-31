//! The Docker side of the gateway (`gateway.rs` decides, this runs it), kept
//! fast: the containers are read in parallel, the answer is cached per
//! worktree while its containers stay the same, and a gateway already running
//! with the wanted configuration is kept instead of recreated.

use std::sync::{Mutex, OnceLock};

use crate::gateway::{
    gateway_base, gateway_layout, gateway_pages, gateway_run_args, is_web_candidate, listening_ports,
    probe_script, published_host_ports,
};
use crate::isolate_ports::port_in_use;
use crate::pages::{is_bento_helper, service_name};
use crate::pages_cache::{config_tag, stack_fingerprint, PagesCache};
use crate::port_probe::ServiceUrl;
use crate::routes::{announced_path, answers_over_tls, compose_rules, plan_routes, Endpoint, RouteRule};
use crate::routes_view::{routes_view, RoutesView, TaskPages};
use crate::tools_image::{self, TOOLS_IMAGE};
use crate::{docker_output, task_containers, Container};

const CONFIG_LABEL: &str = "bento.config";

fn cache() -> &'static Mutex<PagesCache<TaskPages>> {
    static CACHE: OnceLock<Mutex<PagesCache<TaskPages>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PagesCache::default()))
}

fn gateway_name(folder: &str) -> String {
    format!("{folder}-bento-gateway")
}

/// The worktree's stack name (`bento_core::worktree_names::stack_name`):
/// its containers and its gateway are named after it.
fn folder_of(worktree_path: &str) -> String {
    bento_core::worktree_names::stack_name(worktree_path)
}

// The gateway is not part of the fingerprint of the project's stack, but a
// cached answer that relies on it holds only while it runs.
fn fingerprint(worktree_path: &str, containers: &[Container]) -> String {
    let mut print = stack_fingerprint(worktree_path, containers);
    if running(containers, &gateway_name(&folder_of(worktree_path))).is_some() {
        print.push_str("|gateway");
    }
    print
}

fn running<'a>(containers: &'a [Container], name: &str) -> Option<&'a Container> {
    containers.iter().find(|container| container.name == name && container.is_running())
}

// The user's routes for the project decide the answer too.
fn rules_print(user: &[RouteRule]) -> String {
    let mut print = String::new();
    for rule in user {
        print.push_str(&format!("|{}>{}:{:?}", rule.prefix, rule.service, rule.port));
    }
    print
}

/// The worktree's pages and routes, from the cache while its containers and
/// the project's routes are the same.
pub fn cached_pages(
    worktree_path: &str,
    containers: &[Container],
    user: &[RouteRule],
    compute: impl FnOnce() -> (TaskPages, bool),
) -> TaskPages {
    let before = format!("{}{}", fingerprint(worktree_path, containers), rules_print(user));
    let hit = cache().lock().ok().and_then(|cache| cache.get(worktree_path, &before));
    if let Some(pages) = hit {
        return pages;
    }
    let (pages, starting) = compute();
    // Computing may have started the gateway: file the answer under the state
    // it leaves, which the next call will find.
    let after = format!(
        "{}{}{}",
        stack_fingerprint(worktree_path, containers),
        gateway_suffix(worktree_path),
        rules_print(user)
    );
    let starting_at = starting.then(std::time::Instant::now);
    if let Ok(mut cache) = cache().lock() {
        cache.put_at(worktree_path, after, pages.clone(), starting_at);
    }
    pages
}

fn gateway_suffix(worktree_path: &str) -> &'static str {
    let name = gateway_name(&folder_of(worktree_path));
    let state = docker_output(&["inspect", "-f", "{{.State.Running}}", &name]).unwrap_or_default();
    if state.trim() == "true" {
        return "|gateway";
    }
    ""
}

/// The worktree's gateway as it was opened: the pages it serves, the routes
/// it used, and whether a service was still starting (listening on nothing
/// yet), when it has to be opened again soon to reach that one too.
#[derive(Default)]
pub struct OpenedGateway {
    pub pages: Vec<ServiceUrl>,
    pub routes: RoutesView,
    pub starting: bool,
}

/// Opens the worktree's gateway (kept when it already runs as wanted). Nothing
/// when every web service publishes its own port.
pub fn open_gateway(worktree_path: &str, containers: &[Container], user: &[RouteRule]) -> OpenedGateway {
    let folder = folder_of(worktree_path);
    if folder.is_empty() {
        return OpenedGateway::default();
    }
    let name = gateway_name(&folder);
    let (mut endpoints, network, starting) = gateway_endpoints(worktree_path, &folder, containers);
    let nothing = OpenedGateway { starting, ..OpenedGateway::default() };
    let Some(network) = network else {
        let _ = docker_output(&["rm", "-f", &name]);
        return nothing;
    };
    if !tools_image::ensure() {
        return nothing;
    }
    announce(&mut endpoints, &network);
    let compose_file = crate::isolate::task_compose(worktree_path).unwrap_or("docker-compose.yml");
    let compose = std::fs::read_to_string(std::path::Path::new(worktree_path).join(compose_file)).unwrap_or_default();
    let plan = plan_routes(&endpoints, user, &compose_rules(&compose));
    let view = routes_view(&plan);
    // The running gateway's own ports are not taken by "something else".
    let existing = running(containers, &name);
    let own = match existing {
        Some(gateway) => published_host_ports(&gateway.ports),
        None => Vec::new(),
    };
    let busy = |port: u16| !own.contains(&port) && port_in_use(port);
    let layout = gateway_layout(&plan, gateway_base(worktree_path), busy, &mut vec![]);
    let own_ip = network_subnet(&network).and_then(|subnet| subnet.last_host());
    let mut args = gateway_run_args(&name, &network, own_ip.as_deref(), &layout, &plan);
    let tag = config_tag(&args);
    let pages = gateway_pages(&layout, &plan);
    let opened = OpenedGateway { pages, routes: view, starting };
    if existing.is_some() && label_of(&name) == tag {
        return opened;
    }
    args.insert(2, "--label".into());
    args.insert(3, format!("{CONFIG_LABEL}={tag}"));
    let _ = docker_output(&["rm", "-f", &name]);
    let mut refs: Vec<&str> = Vec::with_capacity(args.len());
    for arg in &args {
        refs.push(arg);
    }
    if docker_output(&refs).is_none() {
        return nothing;
    }
    opened
}

// The fixed subnet of a network, if it declares one.
fn network_subnet(network: &str) -> Option<crate::cidr::Cidr> {
    let subnets = docker_output(&["network", "inspect", "-f", "{{range .IPAM.Config}}{{.Subnet}} {{end}}", network])?;
    for subnet in subnets.split_whitespace() {
        let Some(cidr) = crate::cidr::Cidr::parse(subnet) else { continue };
        return Some(cidr);
    }
    None
}

fn label_of(container: &str) -> String {
    let format = format!("{{{{index .Config.Labels \"{CONFIG_LABEL}\"}}}}");
    docker_output(&["inspect", "-f", &format, container]).unwrap_or_default().trim().to_string()
}

// Each container is read on its own thread: its address and the ports it
// listens on are three Docker calls, and a stack has several containers.
// Also whether one listens on nothing yet: still starting.
fn gateway_endpoints(worktree_path: &str, folder: &str, containers: &[Container]) -> (Vec<Endpoint>, Option<String>, bool) {
    let mut targets: Vec<Container> = vec![];
    for container in task_containers(worktree_path, containers) {
        let publishes = !crate::gateway::published_host_ports(&container.ports).is_empty();
        let skip = !container.is_running() || is_bento_helper(&container.name, folder) || publishes;
        if !skip {
            targets.push(container);
        }
    }
    let read: Vec<Reading> = std::thread::scope(|scope| {
        let mut handles = vec![];
        for container in &targets {
            handles.push(scope.spawn(move || read_container(&container.name)));
        }
        let mut read = vec![];
        for handle in handles {
            read.push(handle.join().unwrap_or_default());
        }
        read
    });
    let mut endpoints = vec![];
    let mut network = None;
    let mut starting = false;
    for (index, reading) in read.into_iter().enumerate() {
        starting |= !reading.listens;
        let Some((net, ip)) = reading.address else { continue };
        if reading.web.is_empty() {
            continue;
        }
        let service = service_name(&targets[index].name, folder);
        for port in reading.web {
            endpoints.push(Endpoint { service: service.clone(), ip: ip.clone(), port, announced: None, tls: false });
        }
        network.get_or_insert(net);
    }
    (endpoints, network, starting)
}

// A container as the gateway reads it: its network and address, the ports a
// page can be on, and whether it listens on any port at all.
#[derive(Default)]
struct Reading {
    address: Option<(String, String)>,
    web: Vec<u16>,
    listens: bool,
}

fn read_container(name: &str) -> Reading {
    let listening = container_listening_ports(name);
    let mut web = Vec::new();
    for &port in &listening {
        if is_web_candidate(port) {
            web.push(port);
        }
    }
    Reading { address: container_network(name), web, listens: !listening.is_empty() }
}

// Asks every service where its app lives, all at once, from inside the
// worktree's network (the host cannot reach those IPs).
fn announce(endpoints: &mut [Endpoint], network: &str) {
    if endpoints.is_empty() {
        return;
    }
    let script = probe_script(endpoints);
    let probe = docker_output(&["run", "--rm", "--network", network, TOOLS_IMAGE, "sh", "-c", &script]).unwrap_or_default();
    for endpoint in endpoints {
        endpoint.announced = announced_path(&probe, &endpoint.ip, endpoint.port);
        endpoint.tls = answers_over_tls(&probe, &endpoint.ip, endpoint.port);
    }
}

/// The ports listening for the network inside a running container, from its
/// `/proc/net/tcp` tables (`gateway::listening_ports`): any image, no tool
/// of its own needed.
pub(crate) fn container_listening_ports(container: &str) -> Vec<u16> {
    let tcp = docker_output(&["exec", container, "cat", PROC_TCP]).unwrap_or_default();
    let tcp6 = docker_output(&["exec", container, "cat", PROC_TCP6]).unwrap_or_default();
    listening_ports(&[&tcp, &tcp6])
}

const PROC_TCP: &str = "/proc/net/tcp";
const PROC_TCP6: &str = "/proc/net/tcp6";

// `(network, ip)` of a container on its first network.
fn container_network(container: &str) -> Option<(String, String)> {
    let format = "{{range $name, $net := .NetworkSettings.Networks}}{{$name}} {{$net.IPAddress}}\n{{end}}";
    let out = docker_output(&["inspect", "-f", format, container])?;
    let line = out.lines().find(|line| !line.trim().is_empty())?;
    let (network, ip) = line.trim().split_once(' ')?;
    if ip.is_empty() {
        return None;
    }
    Some((network.to_string(), ip.to_string()))
}

/// The name of the gateway of the worktree at `worktree_path`.
pub fn gateway_of(worktree_path: &str) -> String {
    gateway_name(&folder_of(worktree_path))
}

/// Takes the worktree's gateway down with its stack: it is Bento's own
/// container, not one of the project's compose, so `compose down` leaves it
/// running after the worktree is gone. Opened again when its pages are asked.
pub fn close_gateway(worktree_path: &str) {
    let _ = docker_output(&["rm", "-f", &gateway_of(worktree_path)]);
}

#[cfg(test)]
mod gateway_name_tests {
    use super::*;

    #[test]
    fn a_worktree_s_gateway_is_named_after_its_stack() {
        assert_eq!(gateway_of("/x/aps.worktrees/feat-login"), "aps-feat-login-bento-gateway");
        assert_eq!(gateway_of("/x/deitu-1704"), "deitu-1704-bento-gateway");
    }
}
