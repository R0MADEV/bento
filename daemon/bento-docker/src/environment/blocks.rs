//! Published ports that are not a single TCP page: ranges and UDP.

use crate::isolate_ports::port_items_by_service;

/// Published ports Bento does not open as pages but a worktree still needs
/// apart from the main stack's: a range (`40000-40099:40000-40099/udp`, the
/// media of a call) or a UDP port. Moved together, as many host ports as
/// container ones, in a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortBlock {
    pub host: u16,
    pub container: u16,
    pub count: u16,
    pub udp: bool,
}

impl PortBlock {
    /// Every host port the block holds.
    pub fn host_ports(&self) -> Vec<u16> {
        let mut ports = Vec::with_capacity(usize::from(self.count));
        for offset in 0..self.count {
            ports.push(self.host.saturating_add(offset));
        }
        ports
    }
}

// What a worktree publishes on: the developer's machine only.
const LOOPBACK: &str = "127.0.0.1";

/// The blocks each service of a compose publishes, in file order; a single
/// TCP port is a page (`isolate_ports::host_ports_by_service`), not a block.
pub fn blocks_by_service(content: &str) -> Vec<(String, Vec<PortBlock>)> {
    let mut found = Vec::new();
    for (service, items) in port_items_by_service(content) {
        let mut blocks = Vec::new();
        for item in &items {
            let Some(block) = port_block(item) else { continue };
            blocks.push(block);
        }
        if blocks.is_empty() {
            continue;
        }
        found.push((service, blocks));
    }
    found
}

/// The host run of each block: the one the worktree already had, else the
/// first from `base` up as long as the block where no port is `taken` (the
/// main stack's, other worktrees', this one's) nor `busy` on the machine.
pub fn pick_blocks(
    wanted: &[PortBlock],
    base: u16,
    kept: &[PortBlock],
    busy: impl Fn(u16) -> bool,
    taken: &mut Vec<u16>,
) -> Vec<PortBlock> {
    let mut picked = Vec::with_capacity(wanted.len());
    let mut candidate = base;
    for block in wanted {
        let previous = kept_host(kept, block).filter(|&host| is_run_free(host, block.count, taken, |_| false));
        let host = match previous {
            Some(host) => host,
            None => {
                let Some(free) = free_run(candidate, block.count, taken, &busy) else { continue };
                candidate = free;
                free
            }
        };
        for offset in 0..block.count {
            taken.push(host + offset);
        }
        picked.push(PortBlock { host, ..block.clone() });
    }
    picked
}

/// A block as an item of a `ports:` list.
pub fn block_item(block: &PortBlock) -> String {
    let protocol = if block.udp { "/udp" } else { "" };
    if block.count <= 1 {
        return format!("\"{LOOPBACK}:{}:{}{protocol}\"", block.host, block.container);
    }
    let last = block.count - 1;
    format!(
        "\"{LOOPBACK}:{}-{}:{}-{}{protocol}\"",
        block.host,
        block.host + last,
        block.container,
        block.container + last
    )
}

// `- "IP:H1-H2:C1-C2/udp"`, `- 53:53/udp`: a block when it is a range or
// UDP; none without a host side (Docker picks it) or with sides that differ.
fn port_block(item: &str) -> Option<PortBlock> {
    let mapping = item.strip_prefix('-')?.trim().trim_matches('"').trim_matches('\'');
    let (mapping, udp) = match mapping.rsplit_once('/') {
        Some((ports, "udp")) => (ports, true),
        Some((ports, "tcp")) => (ports, false),
        Some(_) => return None,
        None => (mapping, false),
    };
    let mut parts = mapping.rsplitn(3, ':');
    let (container, container_count) = span(parts.next()?)?;
    let (host, host_count) = span(parts.next()?)?;
    let is_block = udp || container_count > 1;
    if !is_block || host_count != container_count {
        return None;
    }
    Some(PortBlock { host, container, count: container_count, udp })
}

// `40000-40099` → (40000, 100); `53` → (53, 1).
fn span(text: &str) -> Option<(u16, u16)> {
    let Some((first, last)) = text.split_once('-') else {
        return Some((text.parse().ok()?, 1));
    };
    let first: u16 = first.parse().ok()?;
    let last: u16 = last.parse().ok()?;
    let count = last.checked_sub(first)?.checked_add(1)?;
    Some((first, count))
}

fn kept_host(kept: &[PortBlock], block: &PortBlock) -> Option<u16> {
    for previous in kept {
        let is_same = previous.container == block.container && previous.count == block.count && previous.udp == block.udp;
        if is_same {
            return Some(previous.host);
        }
    }
    None
}

// The first free run from `start` up; none left below the last port (the
// block is then not published rather than clashing).
fn free_run(start: u16, count: u16, taken: &[u16], busy: impl Fn(u16) -> bool) -> Option<u16> {
    let mut candidate = start;
    loop {
        if is_run_free(candidate, count, taken, &busy) {
            return Some(candidate);
        }
        candidate = candidate.checked_add(1)?;
    }
}

fn is_run_free(start: u16, count: u16, taken: &[u16], busy: impl Fn(u16) -> bool) -> bool {
    for offset in 0..count {
        let Some(port) = start.checked_add(offset) else { return false };
        if taken.contains(&port) || busy(port) {
            return false;
        }
    }
    true
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
