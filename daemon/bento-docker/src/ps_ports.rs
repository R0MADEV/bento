//! The ports column of `docker ps` (`0.0.0.0:3001->3000/tcp, :::3001->3000/tcp,
//! 33060/tcp, 127.0.0.1:33100-33102->33100-33102/tcp`), read in one place for
//! every reader: the pages, the gateway, the devcontainer's plan, the databases.

/// One port of a container, and the one of this machine leading to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PsPort {
    /// The host port Docker publishes it on; none when it is not published.
    pub host: Option<u16>,
    pub container: u16,
    pub udp: bool,
}

/// Every port of the column, each once (IPv4 and IPv6 list it twice), a
/// range as one entry per port.
pub fn ps_ports(column: &str) -> Vec<PsPort> {
    let mut found = Vec::new();
    for entry in column.split(',') {
        for port in entry_ports(entry.trim()) {
            if !found.contains(&port) {
                found.push(port);
            }
        }
    }
    found
}

const ARROW: &str = "->";
const UDP: &str = "udp";

// `127.0.0.1:33100-33102->33100-33102/tcp`, `33060/tcp`: one per port.
fn entry_ports(entry: &str) -> Vec<PsPort> {
    read_entry(entry).unwrap_or_default()
}

fn read_entry(entry: &str) -> Option<Vec<PsPort>> {
    let (ports, protocol) = entry.rsplit_once('/')?;
    let udp = protocol == UDP;
    let (host, container) = match ports.split_once(ARROW) {
        Some((host, container)) => (host.rsplit(':').next(), container),
        None => (None, ports),
    };
    let (first, last) = range_of(container)?;
    let host_first = match host {
        Some(text) => Some(range_of(text)?.0),
        None => None,
    };
    let mut found = Vec::new();
    for offset in 0..=(last - first) {
        let host = host_first.map(|start| start + offset);
        found.push(PsPort { host, container: first + offset, udp });
    }
    Some(found)
}

// `33100-33102` or `3000`.
fn range_of(text: &str) -> Option<(u16, u16)> {
    let (first, last) = text.split_once('-').unwrap_or((text, text));
    let (first, last): (u16, u16) = (first.parse().ok()?, last.parse().ok()?);
    if last < first {
        return None;
    }
    Some((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(host: Option<u16>, container: u16) -> PsPort {
        PsPort { host, container, udp: false }
    }

    #[test]
    fn a_published_port_is_read_once_for_both_addresses() {
        assert_eq!(ps_ports("0.0.0.0:3001->3000/tcp, :::3001->3000/tcp"), [port(Some(3001), 3000)]);
    }

    #[test]
    fn unpublished_ports_ranges_and_udp_are_read() {
        assert_eq!(ps_ports("33060/tcp, 3306/tcp"), [port(None, 33060), port(None, 3306)]);
        assert_eq!(
            ps_ports("127.0.0.1:33100-33102->33100-33102/tcp"),
            [port(Some(33100), 33100), port(Some(33101), 33101), port(Some(33102), 33102)]
        );
        assert_eq!(ps_ports("127.0.0.1:5000->5000/udp"), [PsPort { host: Some(5000), container: 5000, udp: true }]);
        assert_eq!(ps_ports("[::1]:8080->80/tcp"), [port(Some(8080), 80)]);
    }

    #[test]
    fn an_empty_or_odd_column_has_no_ports() {
        assert!(ps_ports("").is_empty());
        assert!(ps_ports("nonsense, ->/tcp").is_empty());
    }
}
