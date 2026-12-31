//! The TCP ports the processes of a terminal listen on.

//!
//! What a project run without Docker serves (`npm run dev`, `rails s`) is only
//! known from its processes: whatever port it chose, or moved to when another
//! worktree held its own, is found here, on every system.

use std::collections::HashSet;
#[cfg(any(target_os = "macos", windows))]
use std::process::Command;

/// The ports `pids` listen on now, each once, lowest first.
pub fn listening_ports(pids: &HashSet<u32>) -> Vec<u16> {
    if pids.is_empty() {
        return Vec::new();
    }
    ports_of(&listening_pairs(pids), pids)
}

/// Every process (by id) with its parent's, as running now.
pub fn process_parents() -> Vec<(u32, u32)> {
    let mut system = sysinfo::System::new();
    system.refresh_processes();
    let mut parents = Vec::new();
    for (pid, process) in system.processes() {
        let Some(parent) = process.parent() else { continue };
        parents.push((pid.as_u32(), parent.as_u32()));
    }
    parents
}

// `lsof -nP -iTCP -sTCP:LISTEN -Fpn`: `p<pid>` then `n<address>:<port>`.
pub fn parse_lsof(text: &str) -> Vec<(u32, u16)> {
    let mut pairs = Vec::new();
    let mut pid: Option<u32> = None;
    for line in text.lines() {
        if let Some(id) = line.strip_prefix('p') {
            pid = id.trim().parse().ok();
            continue;
        }
        let Some(address) = line.strip_prefix('n') else { continue };
        let (Some(pid), Some(port)) = (pid, port_after_colon(address)) else { continue };
        pairs.push((pid, port));
    }
    pairs
}

// `netstat -ano -p TCP` on Windows: `TCP <local> <foreign> LISTENING <pid>`.
pub fn parse_netstat(text: &str) -> Vec<(u32, u16)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let is_listening = columns.len() == 5 && columns[0] == "TCP" && columns[3] == "LISTENING";
        if !is_listening {
            continue;
        }
        let (Some(port), Ok(pid)) = (port_after_colon(columns[1]), columns[4].parse()) else { continue };
        pairs.push((pid, port));
    }
    pairs
}

// `/proc/net/tcp` on Linux: the listening sockets (state `0A`) by inode,
// with the port in hex after the address.
pub fn parse_proc_tcp(text: &str) -> Vec<(u64, u16)> {
    const LISTEN: &str = "0A";
    let mut sockets = Vec::new();
    for line in text.lines().skip(1) {
        let columns: Vec<&str> = line.split_whitespace().collect();
        if columns.len() < 10 || columns[3] != LISTEN {
            continue;
        }
        let Some((_, hex)) = columns[1].rsplit_once(':') else { continue };
        let (Ok(port), Ok(inode)) = (u16::from_str_radix(hex, 16), columns[9].parse()) else { continue };
        sockets.push((inode, port));
    }
    sockets
}

/// `socket:[31337]` → 31337: what a process's open socket points at.
pub fn socket_inode(link: &str) -> Option<u64> {
    link.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
}

/// The ports `pids` listen on, each once, lowest first.
pub fn ports_of(pairs: &[(u32, u16)], pids: &HashSet<u32>) -> Vec<u16> {
    let mut ports = Vec::new();
    for &(pid, port) in pairs {
        if pids.contains(&pid) && !ports.contains(&port) {
            ports.push(port);
        }
    }
    ports.sort_unstable();
    ports
}

/// `roots` and every process below them.
pub fn descendants(roots: &[u32], parents: &[(u32, u32)]) -> HashSet<u32> {
    let mut owned: HashSet<u32> = HashSet::new();
    for &root in roots {
        owned.insert(root);
    }
    loop {
        let mut grew = false;
        for &(pid, parent) in parents {
            if owned.contains(&parent) && owned.insert(pid) {
                grew = true;
            }
        }
        if !grew {
            return owned;
        }
    }
}

/// Whether a terminal is the worktree's: opened for its task (`scope`), or
/// inside its folder, on any system's separators.
pub fn in_worktree(cwd: &str, scope: Option<&str>, worktree: &str, worktree_scope: &str) -> bool {
    if scope == Some(worktree_scope) {
        return true;
    }
    let root = worktree.trim_end_matches(['/', '\\']);
    let Some(rest) = cwd.strip_prefix(root) else { return false };
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\')
}

fn port_after_colon(address: &str) -> Option<u16> {
    address.rsplit_once(':')?.1.parse().ok()
}

#[cfg(target_os = "macos")]
fn listening_pairs(pids: &HashSet<u32>) -> Vec<(u32, u16)> {
    let mut list = String::new();
    for pid in pids {
        if !list.is_empty() {
            list.push(',');
        }
        list.push_str(&pid.to_string());
    }
    let args = ["-nP", "-iTCP", "-sTCP:LISTEN", "-a", "-p", &list, "-Fpn"];
    let Ok(out) = Command::new("lsof").args(args).output() else { return Vec::new() };
    parse_lsof(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(windows)]
fn listening_pairs(_pids: &HashSet<u32>) -> Vec<(u32, u16)> {
    let Ok(out) = Command::new("netstat").args(["-ano", "-p", "TCP"]).output() else { return Vec::new() };
    parse_netstat(&String::from_utf8_lossy(&out.stdout))
}

// Read from /proc, which every Linux has (lsof often is not installed).
#[cfg(target_os = "linux")]
fn listening_pairs(pids: &HashSet<u32>) -> Vec<(u32, u16)> {
    let mut sockets = Vec::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        sockets.extend(parse_proc_tcp(&std::fs::read_to_string(table).unwrap_or_default()));
    }
    let mut pairs = Vec::new();
    for &pid in pids {
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
        for fd in fds.flatten() {
            let Ok(link) = std::fs::read_link(fd.path()) else { continue };
            let Some(inode) = socket_inode(&link.to_string_lossy()) else { continue };
            for &(socket, port) in &sockets {
                if socket == inode {
                    pairs.push((pid, port));
                }
            }
        }
    }
    pairs
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn listening_pairs(_pids: &HashSet<u32>) -> Vec<(u32, u16)> {
    Vec::new()
}

#[cfg(test)]
#[path = "listening_tests.rs"]
mod tests;
