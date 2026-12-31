use crate::*;
use crate::environment::HOST_PORT_PREFIX as HOST_PREFIX;

/// Finds `${BENTO_HOST_<N>}` container ports referenced in a file (e.g. an override
/// that wires a service by port). bento allocates a host port for each.
fn referenced_bento_hosts(content: &str) -> Vec<u16> {
    let mut out = vec![];
    for part in content.split(HOST_PREFIX).skip(1) {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        let Ok(n) = digits.parse::<u16>() else { continue };
        if out.contains(&n) {
            continue;
        }
        out.push(n);
    }
    out
}

/// Writes the isolated host-port map to `.devcontainer/.env` (auto-loaded by Compose)
/// so the compose/override can build per-worktree URLs via `${BENTO_HOST_*}`. Records
/// the `(container, host)` ports the worktree's plan `published` and allocates a fresh host port for any
/// `${BENTO_HOST_<N>}` the override references but the base doesn't publish (e.g.
/// keycloak). Reuses prior allocations (idempotent) and preserves non-BENTO lines.
pub fn write_bento_env(
    worktree_path: &str,
    devcontainer_dir: &str,
    published: &[(u16, u16)],
) -> Vec<(u16, u16)> {
    let env_path = Path::new(worktree_path).join(devcontainer_dir).join(".env");
    let existing = std::fs::read_to_string(&env_path).unwrap_or_default();
    let mut kept = Vec::new();
    for line in existing.lines() {
        if line.starts_with(HOST_PREFIX) || line.trim().is_empty() {
            continue;
        }
        kept.push(line.to_string());
    }
    let prior = known_ports(&existing);

    let mut pairs = published.to_vec();
    let override_content = std::fs::read_to_string(
        Path::new(worktree_path)
            .join(devcontainer_dir)
            .join("docker-compose.override.yml"),
    )
    .unwrap_or_default();
    let mut next = highest_host(&pairs).unwrap_or(crate::port_probe::PLAN_PORT_BASE) + 1;
    for n in referenced_bento_hosts(&override_content) {
        if pairs.iter().any(|(c, _)| *c == n) {
            continue;
        }
        if let Some((_, h)) = prior.iter().find(|(c, _)| *c == n) {
            pairs.push((n, *h));
            continue;
        }
        while pairs.iter().any(|(_, h)| *h == next) {
            next += 1;
        }
        pairs.push((n, next));
        next += 1;
    }

    let mut lines = kept;
    for (c, h) in &pairs {
        lines.push(format!("{HOST_PREFIX}{c}={h}"));
    }
    if !lines.is_empty() {
        let _ = std::fs::write(&env_path, lines.join("\n") + "\n");
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    

    #[test]
    fn referenced_bento_hosts_finds_refs() {
        let ov = "services:\n  keycloak:\n    ports:\n      - \"${BENTO_HOST_8080:-8080}:8080\"\n";
        assert_eq!(referenced_bento_hosts(ov), vec![8080]);
    }
}

/// `(container, host)` from `BENTO_HOST_<container>=<host>` lines.
pub(crate) fn known_ports(env: &str) -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    for line in env.lines() {
        let Some((container, host)) = line.strip_prefix(HOST_PREFIX).and_then(|rest| rest.split_once('=')) else { continue };
        let (Ok(container), Ok(host)) = (container.parse(), host.trim().parse()) else { continue };
        pairs.push((container, host));
    }
    pairs
}

fn highest_host(pairs: &[(u16, u16)]) -> Option<u16> {
    let mut highest = None;
    for (_, host) in pairs {
        if highest.is_none_or(|top| *host > top) {
            highest = Some(*host);
        }
    }
    highest
}
