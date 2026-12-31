//! IPv4 subnets of any size (`10.189.10.0/24`, `10.50.0.0/16`): whether two
//! overlap, the first free one the size of main's, and where a service's
//! static address lands on the worktree's (the same offset in it).

use std::fmt;

/// How many subnets past main's are tried before giving up.
const MAX_STEPS: u32 = 50;
const BITS: u8 = 32;

/// The smallest network with a host besides its own address and broadcast.
const MIN_WITH_HOSTS: u64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    pub base: u32,
    pub len: u8,
}

impl Cidr {
    /// `a.b.c.d/len`, its base masked; none for anything else (IPv6 included).
    pub fn parse(text: &str) -> Option<Cidr> {
        let (address, len) = text.trim().trim_matches('"').split_once('/')?;
        let len: u8 = len.parse().ok()?;
        if len > BITS {
            return None;
        }
        let ip = parse_ip(address)?;
        let mask = match len {
            0 => 0,
            _ => u32::MAX << (BITS - len),
        };
        Some(Cidr { base: ip & mask, len })
    }

    pub fn size(&self) -> u64 {
        1u64 << (BITS - self.len)
    }

    fn last(&self) -> u64 {
        u64::from(self.base) + self.size() - 1
    }

    pub fn overlaps(&self, other: &Cidr) -> bool {
        u64::from(self.base) <= other.last() && u64::from(other.base) <= self.last()
    }

    /// Its last address a container can have (the one before broadcast):
    /// the one a project, numbering up from the start, leaves free.
    pub fn last_host(&self) -> Option<String> {
        if self.size() < MIN_WITH_HOSTS {
            return None;
        }
        let last_host = u32::try_from(self.last() - 1).ok()?;
        Some(ip_text(last_host))
    }

    fn holds(&self, ip: u32) -> bool {
        u64::from(self.base) <= u64::from(ip) && u64::from(ip) <= self.last()
    }
}

impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", ip_text(self.base), self.len)
    }
}

pub fn parse_ip(text: &str) -> Option<u32> {
    let address: std::net::Ipv4Addr = text.trim().trim_matches('"').parse().ok()?;
    Some(u32::from(address))
}

pub fn ip_text(ip: u32) -> String {
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

/// `ip` of `main` at the same offset in `own`.
pub fn moved(ip: &str, main: &Cidr, own: &Cidr) -> Option<String> {
    let ip = parse_ip(ip)?;
    if !main.holds(ip) {
        return None;
    }
    let offset = ip - main.base;
    Some(ip_text(own.base.checked_add(offset)?))
}

/// The first subnet the size of `main` after it that overlaps none of `used`.
pub fn free_after(main: &Cidr, used: &[Cidr]) -> Option<Cidr> {
    for step in 1..=u64::from(MAX_STEPS) {
        let base = u64::from(main.base) + step * main.size();
        let candidate = Cidr { base: u32::try_from(base).ok()?, len: main.len };
        let taken = used.iter().any(|other| candidate.overlaps(other));
        if !taken {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_host_is_the_one_before_broadcast() {
        assert_eq!(Cidr::parse("10.189.21.0/24").unwrap().last_host().as_deref(), Some("10.189.21.254"));
        assert_eq!(Cidr::parse("172.30.0.0/16").unwrap().last_host().as_deref(), Some("172.30.255.254"));
        assert_eq!(Cidr::parse("10.0.0.0/31").unwrap().last_host(), None, "no room for one more");
    }

    fn cidr(text: &str) -> Cidr {
        Cidr::parse(text).unwrap()
    }

    #[test]
    fn a_subnet_reads_and_writes_back() {
        assert_eq!(cidr("10.189.10.0/24").to_string(), "10.189.10.0/24");
        assert_eq!(cidr("10.50.3.7/16").to_string(), "10.50.0.0/16", "its base masked");
        assert_eq!(Cidr::parse("fd00::/64"), None);
        assert_eq!(Cidr::parse("10.0.0.0"), None);
    }

    #[test]
    fn subnets_overlap_when_they_share_an_address() {
        assert!(cidr("10.50.0.0/16").overlaps(&cidr("10.50.20.0/24")));
        assert!(!cidr("10.50.0.0/16").overlaps(&cidr("10.51.0.0/24")));
    }

    #[test]
    fn an_address_keeps_its_offset_on_the_worktree_s_subnet() {
        assert_eq!(moved("10.189.10.11", &cidr("10.189.10.0/24"), &cidr("10.189.11.0/24")).as_deref(), Some("10.189.11.11"));
        assert_eq!(moved("10.50.3.5", &cidr("10.50.0.0/16"), &cidr("10.51.0.0/16")).as_deref(), Some("10.51.3.5"));
        assert_eq!(moved("192.168.1.1", &cidr("10.50.0.0/16"), &cidr("10.51.0.0/16")), None, "not on main's subnet");
    }

    #[test]
    fn the_free_subnet_is_the_first_after_main_s_no_one_uses() {
        let main = cidr("10.189.10.0/24");
        assert_eq!(free_after(&main, &[]), Some(cidr("10.189.11.0/24")));
        assert_eq!(free_after(&main, &[cidr("10.189.11.0/24"), cidr("10.189.12.0/24")]), Some(cidr("10.189.13.0/24")));
        let wide = cidr("10.50.0.0/16");
        assert_eq!(free_after(&wide, &[cidr("10.51.4.0/24")]), Some(cidr("10.52.0.0/16")), "a /24 inside it is in use");
    }

    #[test]
    fn past_the_last_address_there_is_no_free_subnet() {
        assert_eq!(free_after(&cidr("255.255.255.0/24"), &[]), None);
    }
}
