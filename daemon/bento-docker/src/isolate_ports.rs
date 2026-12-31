//! The host ports a worktree's isolated stack publishes. Each worktree gets
//! its own (`20000 + subnet_offset*100 + last_octet + i`), and its override
//! *replaces* the base compose's list (`!override`): compose otherwise appends
//! override ports to the base ones, so the main stack's fixed host ports
//! (`8003:443`) would still be bound twice and the worktree would not start.


/// One item of a compose `ports:` list: the host port (a variable's default
/// when it is one, `${WEB_PORT:-8080}`) and the container's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortItem {
    pub host: Option<u16>,
    pub container: u16,
}

/// `- "HOST:CONTAINER"`, `- "IP:HOST:CONTAINER"`, `- "${VAR:-HOST}:CONTAINER"`
/// or `- "CONTAINER"`; ranges and protocols other than tcp are not pages.
pub fn port_item(item: &str) -> Option<PortItem> {
    let mapping = item.strip_prefix('-')?.trim().trim_matches('"').trim_matches('\'');
    let mapping = mapping.strip_suffix(TCP).unwrap_or(mapping);
    let Some((host, container)) = mapping.rsplit_once(':') else {
        return Some(PortItem { host: None, container: mapping.parse().ok()? });
    };
    let container = container.parse().ok()?;
    Some(PortItem { host: host_of_item(host), container })
}

const TCP: &str = "/tcp";
const VARIABLE_START: &str = "${";
const DEFAULT_MARK: &str = ":-";

// `8080`, `127.0.0.1:8080`, `${WEB_PORT:-8080}`: the host port it names.
fn host_of_item(host: &str) -> Option<u16> {
    if let Some(variable) = host.strip_prefix(VARIABLE_START) {
        let (_, default) = variable.strip_suffix('}')?.split_once(DEFAULT_MARK)?;
        return default.parse().ok();
    }
    host.rsplit(':').next()?.parse().ok()
}

/// `(host, container)` of an item publishing a fixed host port.
fn port_pair(item: &str) -> Option<(u16, u16)> {
    let found = port_item(item)?;
    Some((found.host?, found.container))
}

const SERVICE_INDENT: usize = 2;

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The items of each service's `ports:` list, in file order; services
/// publishing none are left out. Reads a worktree's own override too
/// (`ports: !override`).
pub fn port_items_by_service(content: &str) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = vec![];
    let mut in_services = false;
    let mut service: Option<String> = None;
    let mut in_ports = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = indent_of(line);
        if indent == 0 {
            in_services = trimmed == "services:";
            service = None;
            continue;
        }
        if !in_services {
            continue;
        }
        if indent == SERVICE_INDENT {
            service = Some(trimmed.trim_end_matches(':').to_string());
            in_ports = false;
            continue;
        }
        if !trimmed.starts_with('-') {
            in_ports = trimmed.starts_with("ports:");
            continue;
        }
        let Some(name) = service.as_ref().filter(|_| in_ports) else {
            continue;
        };
        if found.last().is_none_or(|(last, _)| last != name) {
            found.push((name.clone(), vec![]));
        }
        if let Some((_, items)) = found.last_mut() {
            items.push(without_comment(trimmed).to_string());
        }
    }
    found
}

// A YAML line without the comment after it: a `#` after a space, outside
// quotes (`- "3000:3000"   # frontend`).
fn without_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut previous = ' ';
    for (index, c) in line.char_indices() {
        let is_quote = c == '"' || c == '\'';
        if is_quote && quote == Some(c) {
            quote = None;
        } else if is_quote && quote.is_none() {
            quote = Some(c);
        }
        let is_comment = c == '#' && quote.is_none() && previous.is_whitespace();
        if is_comment {
            return line[..index].trim_end();
        }
        previous = c;
    }
    line
}

/// The `(host, container)` TCP ports each service of a compose publishes, in
/// file order; services publishing none are left out.
pub fn host_ports_by_service(content: &str) -> Vec<(String, Vec<(u16, u16)>)> {
    let mut found = vec![];
    for (service, items) in port_items_by_service(content) {
        let mut pairs = Vec::new();
        for item in &items {
            let Some(pair) = port_pair(item) else { continue };
            pairs.push(pair);
        }
        if pairs.is_empty() {
            continue;
        }
        found.push((service, pairs));
    }
    found
}

/// The container ports each service of the base compose publishes.
pub fn published_by_service(content: &str) -> Vec<(String, Vec<u16>)> {
    let mut found = vec![];
    for (service, pairs) in host_ports_by_service(content) {
        let mut ports = Vec::with_capacity(pairs.len());
        for (_, container) in pairs {
            ports.push(container);
        }
        found.push((service, ports));
    }
    found
}

/// The host port of each container port: the one the worktree already had
/// (its stack may be holding it), else the first from `host_base` up that
/// nothing on the machine (`busy`) nor another service of the worktree
/// (`taken`) uses. A worktree keeps the same ports, so its URLs stay put.
pub fn pick_host_ports(
    container_ports: &[u16],
    host_base: u16,
    kept: &[(u16, u16)],
    busy: impl Fn(u16) -> bool,
    taken: &mut Vec<u16>,
) -> Vec<(u16, u16)> {
    let mut mapped = Vec::with_capacity(container_ports.len());
    let mut candidate = host_base;
    for &container in container_ports {
        let previous = kept_host(kept, container).filter(|host| !taken.contains(host));
        let host = match previous {
            Some(host) => host,
            None => {
                // None left below the last port: not published rather than clashing.
                let Some(free) = first_free(candidate, taken, &busy) else { continue };
                candidate = free;
                free
            }
        };
        taken.push(host);
        mapped.push((host, container));
    }
    mapped
}

fn first_free(start: u16, taken: &[u16], busy: impl Fn(u16) -> bool) -> Option<u16> {
    let mut candidate = start;
    while taken.contains(&candidate) || busy(candidate) {
        candidate = candidate.checked_add(1)?;
    }
    Some(candidate)
}

/// The ports `service` had in the worktree's previous override.
pub fn kept_of<'a>(kept: &'a [(String, Vec<(u16, u16)>)], service: &str) -> &'a [(u16, u16)] {
    for (name, pairs) in kept {
        if name == service {
            return pairs;
        }
    }
    &[]
}

/// Something on this machine listens on `port` (Docker publishes on every
/// interface, so a bind on all of them fails while it holds it).
pub fn port_in_use(port: u16) -> bool {
    std::net::TcpListener::bind(("0.0.0.0", port)).is_err()
}

fn kept_host(kept: &[(u16, u16)], container: u16) -> Option<u16> {
    for &(host, port) in kept {
        if port == container {
            return Some(host);
        }
    }
    None
}

/// The ports `service` publishes in the base compose (none when it is not listed).
pub fn published_of<'a>(published: &'a [(String, Vec<u16>)], service: &str) -> &'a [u16] {
    for (name, ports) in published {
        if name == service {
            return ports;
        }
    }
    &[]
}

/// The ports the main stack publishes for a service — its compose first, then
/// its own override; each once. Nothing else: a port the main keeps inside
/// (a database's) stays inside in every worktree too.
pub fn merged_ports(published: &[u16], exposed: &[u16]) -> Vec<u16> {
    let mut ports: Vec<u16> = vec![];
    for &port in published.iter().chain(exposed) {
        if !ports.contains(&port) {
            ports.push(port);
        }
    }
    ports
}

/// The host ports the main stack publishes — its compose and its own
/// override. They are the main checkout's, running or not: no worktree takes them.
pub fn main_ports(base: &str, main_override: &str) -> Vec<u16> {
    let mut hosts: Vec<u16> = vec![];
    for content in [base, main_override] {
        for (_, pairs) in host_ports_by_service(content) {
            for (host, _) in pairs {
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
    }
    hosts
}

// A worktree's ports open on the developer's own machine only: published on
// every interface they reach the whole network (and on Linux Docker's rules
// go around the firewall), which a branch's database must not.
const LOOPBACK: &str = "127.0.0.1";

/// The contract with any compose project: every service of a worktree learns
/// where each service of that same worktree is (`BENTO_SERVICE_PHP_FPM`), so
/// a project can point at its own backend instead of the main stack's.
pub fn services_env_block(services: &[(String, String)]) -> String {
    if services.is_empty() {
        return String::new();
    }
    let mut yaml = String::from("    environment:\n");
    for (name, ip) in services {
        yaml.push_str(&format!("      {}: \"{ip}\"\n", service_variable(name)));
    }
    yaml
}

fn service_variable(service: &str) -> String {
    let mut variable = String::from(crate::environment::SERVICE_VAR_PREFIX);
    for c in service.chars() {
        let kept = if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' };
        variable.push(kept);
    }
    variable
}

/// The `ports: !override` block of one service.
pub fn ports_block(mapped: &[(u16, u16)]) -> String {
    if mapped.is_empty() {
        return String::new();
    }
    let mut yaml = String::from("    ports: !override\n");
    for (host, container) in mapped {
        yaml.push_str(&format!("      - \"{LOOPBACK}:{host}:{container}\"\n"));
    }
    yaml
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_way_of_writing_a_port_item_is_read_alike() {
        let item = |host: Option<u16>, container: u16| Some(PortItem { host, container });
        assert_eq!(port_item("- \"8080:80\""), item(Some(8080), 80));
        assert_eq!(port_item("- '127.0.0.1:8003:443/tcp'"), item(Some(8003), 443));
        assert_eq!(port_item("- \"${WEB_PORT:-3000}:3000\""), item(Some(3000), 3000));
        assert_eq!(port_item("- \"${WEB_PORT}:3000\""), item(None, 3000), "no default, no fixed port");
        assert_eq!(port_item("- \"9229\""), item(None, 9229));
        assert_eq!(port_item("- \"5000:5000/udp\""), None);
        assert_eq!(port_item("- \"40000-40099:40000-40099\""), None);
    }

    use super::*;

    const COMPOSE: &str = "services:
  db:
    container_name: ${NAME}-db
    networks:
      network:
        ipv4_address: 10.189.3.22
  php-fpm:
    container_name: ${NAME}-fpm
    ports:
      - \"8003:443\"
    networks:
      network:
        ipv4_address: 10.189.3.23
  client:
    ports:
      - 3000:3000
      - \"127.0.0.1:9229:9229\"
networks:
  network:
    ipam:
      config:
        - subnet: 10.189.3.0/24
";

    #[test]
    fn a_port_with_a_comment_after_it_is_still_read() {
        let compose = "services:\n  app:\n    ports:\n      - \"3000:3000\"   # frontend\n      - 8000:8000 # api\n";
        assert_eq!(host_ports_by_service(compose), vec![("app".to_string(), vec![(3000, 3000), (8000, 8000)])]);
    }

    #[test]
    fn a_hash_inside_quotes_is_no_comment() {
        let items = port_items_by_service("services:\n  app:\n    ports:\n      - \"a#b:1\"\n");
        assert_eq!(items, vec![("app".to_string(), vec!["- \"a#b:1\"".to_string()])]);
    }

    #[test]
    fn each_service_lists_the_container_ports_the_base_compose_publishes() {
        let published = published_by_service(COMPOSE);
        assert_eq!(published, [("php-fpm".to_string(), vec![443]), ("client".to_string(), vec![3000, 9229])]);
    }

    #[test]
    fn the_override_replaces_the_base_ports_with_the_worktree_ones() {
        let yaml = ports_block(&[(20523, 443), (20524, 3000)]);
        assert_eq!(
            yaml,
            "    ports: !override\n      - \"127.0.0.1:20523:443\"\n      - \"127.0.0.1:20524:3000\"\n"
        );
    }

    #[test]
    fn a_service_publishing_nothing_gets_no_ports_block() {
        assert_eq!(ports_block(&[]), "");
    }

    #[test]
    fn each_port_starts_from_the_worktree_base_when_free() {
        let mut taken = vec![];
        let mapped = pick_host_ports(&[443, 3000], 20523, &[], |_| false, &mut taken);
        assert_eq!(mapped, [(20523, 443), (20524, 3000)]);
        assert_eq!(taken, [20523, 20524]);
    }

    #[test]
    fn a_port_something_else_uses_moves_to_the_next_free_one() {
        let mut taken = vec![];
        let mapped = pick_host_ports(&[443], 20523, &[], |port| port == 20523 || port == 20524, &mut taken);
        assert_eq!(mapped, [(20525, 443)]);
    }

    #[test]
    fn a_port_another_service_of_the_worktree_took_is_skipped() {
        let mut taken = vec![20523];
        let mapped = pick_host_ports(&[3000], 20523, &[], |_| false, &mut taken);
        assert_eq!(mapped, [(20524, 3000)]);
    }

    #[test]
    fn the_worktree_keeps_the_ports_it_already_had_even_while_its_stack_holds_them() {
        let mut taken = vec![];
        let mapped = pick_host_ports(&[443], 20523, &[(20530, 443)], |_| true, &mut taken);
        assert_eq!(mapped, [(20530, 443)]);
    }

    #[test]
    fn the_main_stack_ports_are_reserved_from_its_compose_and_its_own_override() {
        let main_override = "services:\n  client:\n    ports:\n      - \"3000:3000\"\n";
        assert_eq!(main_ports(COMPOSE, main_override), [8003, 3000, 9229]);
    }

    #[test]
    fn a_worktree_never_takes_a_main_port_even_while_the_main_stack_is_stopped() {
        let mut taken = main_ports(COMPOSE, "");
        let mapped = pick_host_ports(&[443], 8003, &[(3000, 443)], |_| false, &mut taken);
        assert_eq!(mapped, [(8004, 443)]);
    }

    #[test]
    fn the_ports_a_worktree_had_are_read_from_its_override() {
        let previous = "services:\n  php-fpm:\n    container_name: wt-php-fpm\n    ports: !override\n      - \"127.0.0.1:20530:443\"\n";
        assert_eq!(host_ports_by_service(previous), [("php-fpm".to_string(), vec![(20530, 443)])]);
    }

    #[test]
    fn every_service_learns_where_each_service_of_its_worktree_is() {
        let services = [("db".to_string(), "10.189.5.22".to_string()), ("php-fpm".to_string(), "10.189.5.23".to_string())];
        assert_eq!(
            services_env_block(&services),
            "    environment:\n      BENTO_SERVICE_DB: \"10.189.5.22\"\n      BENTO_SERVICE_PHP_FPM: \"10.189.5.23\"\n"
        );
    }

    #[test]
    fn a_stack_without_services_adds_no_environment() {
        assert_eq!(services_env_block(&[]), "");
    }

    #[test]
    fn ports_are_merged_without_repeating_one() {
        assert_eq!(merged_ports(&[443], &[443, 9000]), [443, 9000]);
    }
}
