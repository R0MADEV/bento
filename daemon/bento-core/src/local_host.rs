//! Whether a host name is this machine: localhost and its subdomains,
//! `.local` names, loopback addresses, or a name `hosts` points at a loopback
//! address. The web panel trusts their development certificates and a
//! worktree's browser takes them to the worktree.

const LOOPBACK: [&str; 3] = ["127.0.0.1", "::1", "[::1]"];
const LOCAL_SUFFIXES: [&str; 2] = [".localhost", ".local"];

/// Whether `host` is this machine: localhost and its subdomains, `.local`
/// names, loopback addresses, or a name `hosts` points at a loopback address.
pub fn is_local_host_in(host: &str, hosts: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if host == "localhost" || LOOPBACK.contains(&host.as_str()) {
        return true;
    }
    for suffix in LOCAL_SUFFIXES {
        if host.ends_with(suffix) {
            return true;
        }
    }
    points_here(&host, hosts)
}

fn points_here(host: &str, hosts: &str) -> bool {
    for line in hosts.lines() {
        let entry = line.split('#').next().unwrap_or_default();
        let mut fields = entry.split_whitespace();
        let Some(address) = fields.next() else {
            continue;
        };
        if !LOOPBACK.contains(&address) {
            continue;
        }
        for name in fields {
            if name.eq_ignore_ascii_case(host) {
                return true;
            }
        }
    }
    false
}

pub fn is_local_host(host: &str) -> bool {
    is_local_host_in(host, &hosts_file())
}

const HOSTS: &str = "/etc/hosts";

// Asked on every TLS connection of the panel's pages: the file is read again
// only when it changed.
fn hosts_file() -> String {
    use std::sync::{Mutex, OnceLock};
    use std::time::SystemTime;
    static CACHE: OnceLock<Mutex<(Option<SystemTime>, String)>> = OnceLock::new();
    let modified = modified_at(HOSTS);
    let cache = CACHE.get_or_init(|| Mutex::new((None, String::new())));
    let Ok(mut kept) = cache.lock() else {
        return std::fs::read_to_string(HOSTS).unwrap_or_default();
    };
    let fresh = modified.is_some() && kept.0 == modified;
    if !fresh {
        *kept = (modified, std::fs::read_to_string(HOSTS).unwrap_or_default());
    }
    kept.1.clone()
}

fn modified_at(file: &str) -> Option<std::time::SystemTime> {
    let meta = std::fs::metadata(file).ok()?;
    meta.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localhost_its_subdomains_and_loopback_are_this_machine() {
        for host in ["localhost", "auth-nixon.localhost", "APS.localhost", "printer.local", "127.0.0.1", "[::1]"] {
            assert!(is_local_host_in(host, ""), "{host}");
        }
        assert!(!is_local_host_in("youtube.com", ""));
    }

    #[test]
    fn a_name_hosts_points_at_loopback_is_this_machine() {
        let hosts = "127.0.0.1 dev.irontec # mine\n10.0.0.1 far.irontec\n";
        assert!(is_local_host_in("dev.irontec", hosts));
        assert!(!is_local_host_in("far.irontec", hosts));
    }
}
