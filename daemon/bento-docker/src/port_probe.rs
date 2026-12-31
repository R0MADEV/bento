use crate::*;


#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct ServiceUrl {
    pub service: String,
    pub url: String,
}

// Inspect a running container to get the ports it listens on internally.
// Tries ExposedPorts first; falls back to /proc/net/tcp6 + /proc/net/tcp
// Query docker inspect for the actual host port bound to an internal port of a
// running container. Returns None if the container is not running or has no binding.
pub fn get_actual_host_port(container_name: &str, internal_port: u16) -> Option<u16> {
    let bin = docker_bin()?;
    let format = "{{json .HostConfig.PortBindings}}";
    let out = Command::new(&bin)
        .args(["inspect", "--format", format, container_name])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // Parse: {"3000/tcp":[{"HostIp":"","HostPort":"20231"}], ...}
    let key = format!("{}/tcp", internal_port);
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get(&key)?
        .as_array()?
        .first()?
        .get("HostPort")?
        .as_str()?
        .parse()
        .ok()
}

// Read the Vite base path from a running container.
// Finds the Vite process working directory via /proc/<pid>/cwd, then reads
// vite.config.{ts,js} from there and extracts the `base` option.
// Returns Some("/brand/") etc. when found, None otherwise.
pub fn get_vite_base_path(container_name: &str) -> Option<String> {
    let bin = docker_bin()?;
    // Find the PID of the running Vite process.
    let pgrep_out = Command::new(&bin)
        .args([
            "exec",
            container_name,
            "pgrep",
            "-f",
            "node_modules/.bin/vite",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let pid = String::from_utf8_lossy(&pgrep_out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(String::from)?;
    // Resolve the working directory of that process.
    let cwd_out = Command::new(&bin)
        .args([
            "exec",
            container_name,
            "readlink",
            &format!("/proc/{}/cwd", pid),
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let cwd = String::from_utf8_lossy(&cwd_out.stdout).trim().to_string();
    if cwd.is_empty() {
        return None;
    }
    // Try vite.config.ts then vite.config.js from the working directory.
    for config_name in &["vite.config.ts", "vite.config.js"] {
        let config_path = format!("{}/{}", cwd, config_name);
        let cat_out = Command::new(&bin)
            .args(["exec", container_name, "cat", &config_path])
            .output()
            .ok()
            .filter(|o| o.status.success());
        let content = match cat_out {
            Some(o) => String::from_utf8_lossy(&o.stdout).to_string(),
            None => continue,
        };
        for line in content.lines() {
            let t = line.trim();
            // Match: const base = '/brand/';  or  base: '/brand/',
            let rest = if let Some(r) = t.strip_prefix("const base = ") {
                r
            } else if let Some(r) = t.strip_prefix("base:") {
                r.trim()
            } else {
                continue;
            };
            let path = rest
                .trim()
                .trim_end_matches([',', ';'])
                .trim_matches(|c: char| c == '\'' || c == '"');
            if !path.is_empty() && path.starts_with('/') && path != "/" {
                return Some(path.to_string());
            }
        }
    }
    None
}

// Generic HTTP probe: connects to localhost:host_port, sends GET /, reads the
// response status and Location header. Returns the usable path:
//   - 200 → "/"
//   - 3xx + Location → the redirect path
//   - anything else (timeout, 404, hang) → ""
// Used as fallback when no Vite process is detected.
pub fn probe_http_path(host_port: u16) -> String {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let addr: SocketAddr = match format!("{PROBED_HOST}:{host_port}").parse() {
        Ok(a) => a,
        Err(_) => return String::new(),
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
        return String::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let request = format!(
        "GET / HTTP/1.1\r\nHost: localhost:{}\r\nConnection: close\r\n\r\n",
        host_port
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return String::new();
    }

    let mut reader = BufReader::new(&stream);
    let mut status_line = String::new();
    if reader.read_line(&mut status_line).is_err() {
        return String::new();
    }
    let status = crate::routes::status_of(&status_line);

    let mut location = None;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(value) = trimmed.strip_prefix(LOCATION) {
            location = Some(value.trim().to_string());
        }
        line.clear();
    }
    crate::routes::root_path(status, location.as_deref(), PROBED_HOST).unwrap_or_default()
}

const LOCATION: &str = "Location:";
const PROBED_HOST: &str = "127.0.0.1";


/// Builds browsable localhost URLs from `(containerPort, hostPort)` pairs — every
/// isolated port (base compose + override), so bento lists the frontend/backend/etc.
pub fn pairs_to_urls(pairs: &[(u16, u16)]) -> Vec<ServiceUrl> {
    let mut urls = Vec::with_capacity(pairs.len());
    for &(container, host) in pairs {
        if !crate::pages::is_web_candidate(container) {
            continue;
        }
        urls.push(ServiceUrl { service: crate::pages::port_label(container), url: crate::pages::page_url(host, container) });
    }
    urls
}

/// Deterministic per-worktree port offset (1..=90) for projects without a custom
/// subnet — FNV-1a so it's stable across runs without Date/random.
/// How many port slots worktrees are spread over.
const SLOTS: u16 = 90;
/// How many ports each slot holds.
pub const SLOT_WIDTH: u16 = 100;
/// Where the planned pages of worktrees start, and where their gateways do.
pub const PLAN_PORT_BASE: u16 = 20000;
pub const GATEWAY_PORT_BASE: u16 = 30000;

pub fn stable_port_offset(seed: &str) -> u16 {
    let hash = bento_core::fnv::fnv1a_32(seed.as_bytes());
    1 + (hash % u32::from(SLOTS)) as u16
}


#[cfg(test)]
mod tests {
    use super::*;
    
    

    #[test]
    fn stable_port_offset_is_deterministic_and_bounded() {
        let a = stable_port_offset("konect-nixon-nixon-459");
        assert_eq!(a, stable_port_offset("konect-nixon-nixon-459"));
        assert!((1..=90).contains(&a));
    }

    #[test]
    fn pairs_to_urls_builds_localhost_urls() {
        let urls = pairs_to_urls(&[(8108, 20100), (3000, 20104)]);
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0].url, "http://localhost:20100");
        assert_eq!(urls[1].url, "http://localhost:20104");
    }

    /// PayloadAgents: Postgres and Redis were listed as pages to open.
    #[test]
    fn a_data_store_is_not_a_page() {
        let urls = pairs_to_urls(&[(5432, 20102), (6379, 20103), (3000, 20104)]);
        assert_eq!(urls.len(), 1, "{urls:?}");
        assert_eq!(urls[0].url, "http://localhost:20104");
    }
}
