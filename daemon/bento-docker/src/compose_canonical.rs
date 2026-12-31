//! The resolved stack (`compose_config`) written as one compose shape: two
//! spaces of indent, every port as `"[IP:]HOST:CONTAINER[/udp]"`, a run of
//! ports as a range, static addresses and the subnets they live on. The
//! planner only ever reads this shape, whatever the project wrote.

use crate::compose_config::{Resolved, ResolvedPort};

pub(crate) fn write(resolved: &Resolved, range_min: usize) -> String {
    let mut yaml = String::from("services:\n");
    for service in &resolved.services {
        yaml.push_str(&format!("  {}:\n", service.name));
        let items = port_items(&service.ports, range_min);
        if !items.is_empty() {
            yaml.push_str("    ports:\n");
            for item in items {
                yaml.push_str(&format!("      - \"{item}\"\n"));
            }
        }
        if !service.addresses.is_empty() {
            yaml.push_str("    networks:\n");
            for (network, ip) in &service.addresses {
                yaml.push_str(&format!("      {network}:\n        ipv4_address: {ip}\n"));
            }
        }
    }
    let mut networks = String::new();
    for network in &resolved.networks {
        let Some(subnet) = &network.subnet else { continue };
        networks.push_str(&format!("  {}:\n    ipam:\n      config:\n        - subnet: {subnet}\n", network.key));
    }
    if !networks.is_empty() {
        yaml.push_str("networks:\n");
        yaml.push_str(&networks);
    }
    yaml
}

// The ports as list items, a run of `range_min` or more consecutive ones
// (same protocol and address, both sides consecutive) as one range.
fn port_items(ports: &[ResolvedPort], range_min: usize) -> Vec<String> {
    let mut items = Vec::new();
    let mut index = 0;
    while index < ports.len() {
        let run = run_length(ports, index);
        if run < range_min {
            items.push(single(&ports[index]));
            index += 1;
            continue;
        }
        items.push(range(&ports[index], &ports[index + run - 1]));
        index += run;
    }
    items
}

fn run_length(ports: &[ResolvedPort], start: usize) -> usize {
    let mut length = 1;
    while start + length < ports.len() {
        let previous = &ports[start + length - 1];
        let next = &ports[start + length];
        let follows = next.udp == previous.udp
            && next.host_ip == previous.host_ip
            && Some(next.published) == previous.published.checked_add(1)
            && Some(next.target) == previous.target.checked_add(1);
        if !follows {
            break;
        }
        length += 1;
    }
    length
}

fn address(port: &ResolvedPort) -> String {
    let Some(ip) = &port.host_ip else { return String::new() };
    format!("{ip}:")
}

fn protocol(port: &ResolvedPort) -> &'static str {
    if port.udp { "/udp" } else { "" }
}

fn single(port: &ResolvedPort) -> String {
    format!("{}{}:{}{}", address(port), port.published, port.target, protocol(port))
}

fn range(first: &ResolvedPort, last: &ResolvedPort) -> String {
    format!("{}{}-{}:{}-{}{}", address(first), first.published, last.published, first.target, last.target, protocol(first))
}
