//! A worktree's own environment, whatever runs it: which services it has,
//! the host ports and addresses each gets so it runs beside the main stack and
//! every other worktree, and the routes to its pages. Each kind of environment
//! (a compose stack, a devcontainer, processes run in its terminals) only reads
//! its services and applies the plan; the deciding is here, once, for all.

pub use crate::port_probe::stable_port_offset;
use crate::port_probe::{PLAN_PORT_BASE, SLOT_WIDTH};
use crate::cidr::{moved, Cidr};
use crate::isolate_ports::{
    host_ports_by_service, kept_of, main_ports, merged_ports, pick_host_ports, port_items_by_service,
    published_by_service, published_of,
};

#[derive(Clone, Debug, PartialEq, Eq)]
/// A service of a stack and the static address it has on each network
/// that gives it one: `(network, ipv4_address)`.
pub struct StackService {
    pub name: String,
    pub addresses: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// A network of the stack with a subnet of its own (any size) and the one
/// the worktree gets for it, the same size, apart from every other.
pub struct Subnet {
    pub network: String,
    pub main: Cidr,
    pub own: Cidr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// A static address of a service, main's and the worktree's.
pub struct Address {
    pub network: String,
    pub main_ip: String,
    pub ip: String,
}

/// What a worktree's plan is made from.
/// The variable Compose names a stack's project by.
pub const PROJECT_NAME_VAR: &str = "COMPOSE_PROJECT_NAME";
pub use bento_core::HOST_PORT_PREFIX;
/// What each service's address is told to the others as (`BENTO_SERVICE_<NAME>`).
pub const SERVICE_VAR_PREFIX: &str = "BENTO_SERVICE_";

pub struct PlanInput<'a> {
    /// The worktree's folder name: it prefixes its containers.
    pub worktree_dir: &'a str,
    /// The project's compose.
    pub base: &'a str,
    /// The main checkout's own override.
    pub main_override: &'a str,
    /// This worktree's previous override: it keeps the ports it had.
    pub previous: &'a str,
    /// Every other worktree's override.
    pub siblings: &'a [String],
    /// The worktree's subnet for each network of the stack that has one.
    pub subnets: &'a [Subnet],
    /// The project's other compose files layered on the base (a devcontainer
    /// recipe's override): their services and ports are the stack's too.
    pub layers: &'a [String],
    /// `(container, host)` ports the worktree had before any override of
    /// Bento's own (a devcontainer's `.env`).
    pub known: &'a [(u16, u16)],
    /// Host ports other projects' worktrees hold (`ledger`).
    pub claimed: &'a [u16],
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// What the worktree gets for one service.
pub struct PlannedService {
    pub name: String,
    pub container: String,
    pub ports: Vec<(u16, u16)>,
    pub blocks: Vec<PortBlock>,
    pub addresses: Vec<Address>,
}

impl PlannedService {
    /// Its first address on the worktree's subnets, if it has a static one.
    pub fn ip(&self) -> Option<&str> {
        self.addresses.first().map(|address| address.ip.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreePlan {
    pub services: Vec<PlannedService>,
    pub subnets: Vec<Subnet>,
    /// The worktree's own project name, when the stack fixes one.
    pub project: Option<String>,
    /// What it holds apart from main besides ports and addresses: the images
    /// it builds, its volumes (`compose_config::state_isolation`).
    pub state: crate::compose_config::StateIsolation,
    /// `(service, variables)` its environment holds apart from main's: an
    /// address of main's names given as the worktree's own (`own_names`).
    pub environment: Vec<(String, Vec<(String, String)>)>,
    /// Main's names the worktree answers with its own addresses, written in
    /// the plan to show them.
    pub own_names: Vec<crate::own_names::OwnName>,
    /// The stack's own proxy, given the worktree's routes (`stack_proxy`).
    pub own_proxy: Option<crate::stack_proxy::OwnProxy>,
}

/// Every service of a compose, with the static address it has on its network
/// if it declares one. A stack without static addresses is listed too.
pub fn stack_services(compose: &str) -> Vec<StackService> {
    let mut services: Vec<StackService> = Vec::new();
    let mut in_services = false;
    let mut network = String::new();
    for line in compose.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_top_level = !line.starts_with(' ') && !line.starts_with('\t');
        if is_top_level {
            in_services = trimmed == "services:";
            continue;
        }
        if !in_services {
            continue;
        }
        let is_service = line.starts_with("  ") && !line.starts_with("   ") && trimmed.ends_with(':');
        if is_service {
            services.push(StackService { name: trimmed.trim_end_matches(':').to_string(), addresses: Vec::new() });
            continue;
        }
        // The network an address is given on is the key above it.
        if trimmed.ends_with(':') && trimmed != "networks:" {
            network = trimmed.trim_end_matches(':').to_string();
            continue;
        }
        let Some(address) = trimmed.strip_prefix("ipv4_address:") else { continue };
        let Some(service) = services.last_mut() else { continue };
        service.addresses.push((network.clone(), address.trim().trim_matches('"').to_string()));
    }
    services
}

/// Each network of a compose that fixes its subnet, with it.
pub fn static_networks(compose: &str) -> Vec<(String, Cidr)> {
    let mut found: Vec<(String, Cidr)> = Vec::new();
    let mut in_networks = false;
    let mut network = String::new();
    for line in compose.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_top_level = !line.starts_with(' ') && !line.starts_with('\t');
        if is_top_level {
            in_networks = trimmed == "networks:";
            continue;
        }
        if !in_networks {
            continue;
        }
        let is_network = line.starts_with("  ") && !line.starts_with("   ") && trimmed.ends_with(':');
        if is_network {
            network = trimmed.trim_end_matches(':').to_string();
            continue;
        }
        let value = trimmed.strip_prefix("- subnet:").or_else(|| trimmed.strip_prefix("subnet:"));
        let Some(cidr) = value.and_then(Cidr::parse) else { continue };
        let is_known = found.iter().any(|(name, _)| name == &network);
        if !is_known {
            found.push((network.clone(), cidr));
        }
    }
    found
}

/// The host ports no worktree may take: those of the main stack (its compose
/// and its own override, running or not) and those every other worktree of
/// the repository already has, even with its stack stopped.
pub fn reserved_ports(base: &str, main_override: &str, siblings: &[String]) -> Vec<u16> {
    let mut ports = main_ports(base, main_override);
    let mut add = |port: u16| {
        if !ports.contains(&port) {
            ports.push(port);
        }
    };
    for sibling in siblings {
        for (_, pairs) in host_ports_by_service(sibling) {
            for (host, _) in pairs {
                add(host);
            }
        }
    }
    let mut every = vec![base, main_override];
    for sibling in siblings {
        every.push(sibling);
    }
    for content in every {
        for (_, blocks) in blocks_by_service(content) {
            for block in blocks {
                for port in block.host_ports() {
                    add(port);
                }
            }
        }
    }
    ports
}

/// What the worktree gets for each service of its stack: its own container,
/// free host ports for those the main stack publishes, and, on a stack with
/// static addresses, the same address on the worktree's own subnet.
pub fn plan_worktree(input: &PlanInput, busy: impl Fn(u16) -> bool) -> WorktreePlan {
    let published = published_by_service(input.base);
    let main_published = published_by_service(input.main_override);
    let kept = host_ports_by_service(input.previous);
    let blocks = blocks_by_service(input.base);
    let main_blocks = blocks_by_service(input.main_override);
    let kept_blocks = blocks_by_service(input.previous);
    let mut taken = reserved_ports(input.base, input.main_override, input.siblings);
    for port in layer_hosts(input.layers) {
        if !taken.contains(&port) {
            taken.push(port);
        }
    }
    for &port in input.claimed {
        if !taken.contains(&port) {
            taken.push(port);
        }
    }
    let layered = layer_ports(input.layers);
    // The ports the worktree already had are its services' from the start:
    // one planned earlier never takes a port another one had.
    let had_by_all = previous_hosts(&kept, &kept_blocks);
    for &port in &had_by_all {
        if !taken.contains(&port) {
            taken.push(port);
        }
    }
    let mut services = Vec::new();
    for (index, service) in layered_services(input).into_iter().enumerate() {
        let own = previous_hosts_of(&kept, &kept_blocks, &service.name);
        taken.retain(|port| !own.contains(port));
        let addresses = moved_addresses(input.subnets, &service.addresses);
        let base_port = port_base(input, &service.addresses, index);
        let main_ports = merged_ports(published_of(&published, &service.name), published_of(&main_published, &service.name));
        let ports = merged_ports(&main_ports, published_of(&layered, &service.name));
        let had = with_known(kept_of(&kept, &service.name), &ports, input.known);
        let mapped = pick_host_ports(&ports, base_port, &had, &busy, &mut taken);
        let wanted = merged_blocks(blocks_of(&blocks, &service.name), blocks_of(&main_blocks, &service.name));
        let moved = pick_blocks(&wanted, base_port, blocks_of(&kept_blocks, &service.name), &busy, &mut taken);
        services.push(PlannedService {
            container: format!("{}-{}", input.worktree_dir, service.name),
            name: service.name,
            ports: mapped,
            blocks: moved,
            addresses,
        });
    }
    let project = names_its_project(input.base).then(|| input.worktree_dir.to_string());
    WorktreePlan { services, subnets: input.subnets.to_vec(), project, state: Default::default(), environment: Vec::new(), own_names: Vec::new(), own_proxy: None }
}

/// The main stack's address of each moved service and the worktree's, for
/// the helpers that lead the first to the second.
pub fn redirect_moves(plan: &WorktreePlan) -> Vec<(String, String, String)> {
    let mut moves = Vec::new();
    for service in &plan.services {
        for address in &service.addresses {
            moves.push((service.name.clone(), address.main_ip.clone(), address.ip.clone()));
        }
    }
    moves
}

// The base's services, then those only a layer adds.
fn layered_services(input: &PlanInput) -> Vec<StackService> {
    let mut services = stack_services(input.base);
    for layer in input.layers {
        for service in stack_services(layer) {
            let mut is_known = false;
            for known in &services {
                if known.name == service.name {
                    is_known = true;
                }
            }
            if !is_known {
                services.push(service);
            }
        }
    }
    services
}

// The container ports each layer publishes, its host side written any way
// (`${BENTO_HOST_8080:-8080}:8080`): Bento gives the host side.
fn layer_ports(layers: &[String]) -> Vec<(String, Vec<u16>)> {
    let mut found: Vec<(String, Vec<u16>)> = Vec::new();
    for layer in layers {
        for (service, items) in port_items_by_service(layer) {
            let mut ports = Vec::new();
            for item in &items {
                let Some(port) = layer_container_port(item) else { continue };
                ports.push(port);
            }
            found.push((service, ports));
        }
    }
    found
}

/// The host ports the layers declare (`9000:9000`, or the default of
/// `${BENTO_HOST_8080:-8080}:8080`): the main checkout's, as its layers are.
pub fn layer_hosts(layers: &[String]) -> Vec<u16> {
    let mut hosts = Vec::new();
    for layer in layers {
        for (_, items) in port_items_by_service(layer) {
            for item in &items {
                let Some(host) = layer_host_port(item) else { continue };
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
    }
    hosts
}

fn layer_host_port(item: &str) -> Option<u16> {
    crate::isolate_ports::port_item(item)?.host
}

// The container port of an item publishing one on the host.
fn layer_container_port(item: &str) -> Option<u16> {
    let found = crate::isolate_ports::port_item(item)?;
    found.host?;
    Some(found.container)
}

// Every host port the worktree's previous plan held, pages and blocks.
fn previous_hosts(kept: &[(String, Vec<(u16, u16)>)], kept_blocks: &[(String, Vec<PortBlock>)]) -> Vec<u16> {
    let mut hosts = Vec::new();
    for (service, _) in kept {
        hosts.extend(previous_hosts_of(kept, kept_blocks, service));
    }
    for (service, _) in kept_blocks {
        hosts.extend(previous_hosts_of(kept, kept_blocks, service));
    }
    hosts
}

// The host ports `service` held in the worktree's previous plan.
fn previous_hosts_of(kept: &[(String, Vec<(u16, u16)>)], kept_blocks: &[(String, Vec<PortBlock>)], service: &str) -> Vec<u16> {
    let mut hosts = Vec::new();
    for &(host, _) in kept_of(kept, service) {
        hosts.push(host);
    }
    for block in blocks_of(kept_blocks, service) {
        hosts.extend(block.host_ports());
    }
    hosts
}

// What the worktree had for these ports: its override's, else what it
// knew before Bento's override (`(container, host)`).
fn with_known(kept: &[(u16, u16)], ports: &[u16], known: &[(u16, u16)]) -> Vec<(u16, u16)> {
    let mut had = kept.to_vec();
    for &(container, host) in known {
        let is_wanted = ports.contains(&container);
        let mut is_kept = false;
        for &(_, kept_container) in kept {
            if kept_container == container {
                is_kept = true;
            }
        }
        if is_wanted && !is_kept {
            had.push((host, container));
        }
    }
    had
}

// A compose that fixes its project name (`name: nixon`) would make every
// worktree's stack the main one's: the worktree's override names its own.
fn names_its_project(compose: &str) -> bool {
    for line in compose.lines() {
        if line.starts_with("name:") {
            return true;
        }
    }
    false
}

fn blocks_of<'a>(blocks: &'a [(String, Vec<PortBlock>)], service: &str) -> &'a [PortBlock] {
    for (name, list) in blocks {
        if name == service {
            return list;
        }
    }
    &[]
}

// The blocks the main stack publishes for a service, its compose first, then
// its own override; each once.
fn merged_blocks(published: &[PortBlock], exposed: &[PortBlock]) -> Vec<PortBlock> {
    let mut merged: Vec<PortBlock> = Vec::new();
    for block in published.iter().chain(exposed) {
        let mut is_known = false;
        for known in &merged {
            if known.container == block.container && known.udp == block.udp {
                is_known = true;
            }
        }
        if !is_known {
            merged.push(block.clone());
        }
    }
    merged
}

// Each static address on the worktree's subnet of its network, at the same
// offset in it as in main's.
fn moved_addresses(subnets: &[Subnet], addresses: &[(String, String)]) -> Vec<Address> {
    let mut found = Vec::new();
    for (network, main_ip) in addresses {
        let Some(subnet) = subnets.iter().find(|subnet| &subnet.network == network) else { continue };
        let Some(ip) = moved(main_ip, &subnet.main, &subnet.own) else { continue };
        found.push(Address { network: network.clone(), main_ip: main_ip.clone(), ip });
    }
    found
}

// Where a service's host ports start looking, so each worktree's stay apart
// and put: on its subnet, 20000 + the subnet's offset × 100 + the address's
// last octet; without one, from the worktree's own stable slot.
fn port_base(input: &PlanInput, addresses: &[(String, String)], index: usize) -> u16 {
    let slot = u16::try_from(index).unwrap_or(0);
    let Some(subnet) = input.subnets.first() else {
        return PLAN_PORT_BASE + stable_port_offset(input.worktree_dir) * SLOT_WIDTH + slot;
    };
    // How many subnets past main's the worktree's is.
    let steps = (u64::from(subnet.own.base).saturating_sub(u64::from(subnet.main.base))) / subnet.main.size();
    let offset = u16::try_from(steps).unwrap_or(0);
    let octet = last_octet(addresses).unwrap_or(slot);
    PLAN_PORT_BASE.saturating_add(offset.saturating_mul(SLOT_WIDTH)).saturating_add(octet)
}

// The last number of a service's first address (`10.189.21.5` → 5).
fn last_octet(addresses: &[(String, String)]) -> Option<u16> {
    let (_, ip) = addresses.first()?;
    let last = ip.rsplit('.').next()?;
    last.parse().ok()
}

pub use compose_files::{compose_env, override_of, own_file, plan_env, project_compose, BENTO_COMPOSE, COMPOSE_NAMES};
pub use blocks::{block_item, blocks_by_service, pick_blocks, PortBlock};
pub use local::{local_base, local_env, local_port};
pub use ledger::{
    claimed_by_others, claimed_subnets, ledger_text, parse_ledger, with_entry, with_ports, without_missing, Ledger,
    LedgerEntry, MAIN,
};
pub use yaml::{override_yaml, plan_tag_of, PLAN_LABEL};

mod blocks;
mod compose_files;
mod ledger;
mod local;
mod yaml;

#[cfg(test)]
mod tests;
