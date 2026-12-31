//! The host ports and subnets every worktree of every project holds.
//!
//! Within one repository a worktree sees the others' overrides, but two
//! projects' worktrees do not see each other: stopped, nothing on the machine
//! holds their ports or subnets, and both would get the same ones. Every
//! worktree records what it holds here (and its main checkout's subnet, under
//! `<main>#main`), and none takes another's.

/// What one worktree (or a main checkout, or a worktree's own port) holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LedgerEntry {
    pub path: String,
    pub ports: Vec<u16>,
    #[serde(default)]
    pub subnets: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    pub entries: Vec<LedgerEntry>,
}

/// Every port another entry holds, each once.
pub fn claimed_by_others(ledger: &Ledger, this: &str) -> Vec<u16> {
    let mut claimed = Vec::new();
    for entry in &ledger.entries {
        if entry.path == this {
            continue;
        }
        for &port in &entry.ports {
            if !claimed.contains(&port) {
                claimed.push(port);
            }
        }
    }
    claimed
}

/// Every subnet another entry holds, each once.
pub fn claimed_subnets(ledger: &Ledger, this: &str) -> Vec<String> {
    let mut claimed: Vec<String> = Vec::new();
    for entry in &ledger.entries {
        if entry.path == this {
            continue;
        }
        for subnet in &entry.subnets {
            if !claimed.contains(subnet) {
                claimed.push(subnet.clone());
            }
        }
    }
    claimed
}

/// The ledger with `this` holding `ports` and no subnet, and nothing else.
pub fn with_ports(ledger: &Ledger, this: &str, ports: &[u16]) -> Ledger {
    with_entry(ledger, this, ports, &[])
}

/// The ledger with `this` holding `ports` and `subnets`, and nothing else.
pub fn with_entry(ledger: &Ledger, this: &str, ports: &[u16], subnets: &[String]) -> Ledger {
    let mut entries = Vec::with_capacity(ledger.entries.len() + 1);
    for entry in &ledger.entries {
        if entry.path != this {
            entries.push(entry.clone());
        }
    }
    entries.push(LedgerEntry { path: this.to_string(), ports: ports.to_vec(), subnets: subnets.to_vec() });
    Ledger { entries }
}

/// The ledger without the folders no longer on disk: removed, what they held
/// is free again.
pub fn without_missing(ledger: &Ledger, exists: impl Fn(&str) -> bool) -> Ledger {
    let mut entries = Vec::with_capacity(ledger.entries.len());
    for entry in &ledger.entries {
        if exists(entry_folder(&entry.path)) {
            entries.push(entry.clone());
        }
    }
    Ledger { entries }
}

// The folder an entry is for: a worktree's own port is kept under
// `<worktree>#local`, a main checkout's subnet under `<main>#main`.
fn entry_folder(path: &str) -> &str {
    for suffix in [LOCAL, MAIN] {
        if let Some(folder) = path.strip_suffix(suffix) {
            return folder;
        }
    }
    path
}

/// The key of a worktree's own port.
pub const LOCAL: &str = "#local";
/// The key of a main checkout's subnet.
pub const MAIN: &str = "#main";

/// The ledger as stored; an unreadable one is empty (ports are then only
/// checked against the machine and the repository).
pub fn parse_ledger(text: &str) -> Ledger {
    let Ok(entries) = serde_json::from_str::<Vec<LedgerEntry>>(text) else { return Ledger::default() };
    Ledger { entries }
}

pub fn ledger_text(ledger: &Ledger) -> String {
    serde_json::to_string_pretty(&ledger.entries).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
