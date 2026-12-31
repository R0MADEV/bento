//! A worktree run without Docker: the port its terminals' servers use.
//!
//! Each worktree gets one port of its own, the same every time, recorded in
//! Bento's ledger beside its stack's (`<worktree>#local`), so no worktree of
//! any project, nor its own stack, takes it. Its terminals learn it as `PORT`
//! (Next, Rails, Express and most servers honour it) and `BENTO_PORT`.

use super::ledger::{claimed_by_others, with_ports, Ledger, LOCAL};
use crate::port_probe::stable_port_offset;

/// Where a worktree's own port starts looking: apart from the stacks'
/// (20000–29999) and the gateways' (30000–39999).
pub fn local_base(worktree: &str) -> u16 {
    41000 + stable_port_offset(worktree) * 10
}

/// The worktree's port: the one it already has, else the first free one
/// from its base; and the ledger recording it. None when none is left.
pub fn local_port(ledger: &Ledger, worktree: &str, busy: impl Fn(u16) -> bool) -> (Option<u16>, Ledger) {
    let key = format!("{worktree}{LOCAL}");
    for entry in &ledger.entries {
        let Some(&port) = entry.ports.first().filter(|_| entry.path == key) else { continue };
        return (Some(port), ledger.clone());
    }
    let taken = claimed_by_others(ledger, &key);
    let mut candidate = local_base(worktree);
    while taken.contains(&candidate) || busy(candidate) {
        let Some(next) = candidate.checked_add(1) else { return (None, ledger.clone()) };
        candidate = next;
    }
    (Some(candidate), with_ports(ledger, &key, &[candidate]))
}

/// What a worktree's terminal learns: its port as `BENTO_PORT`, and as `PORT`
/// unless it was opened with one.
pub fn local_env(port: Option<u16>, given: &[(String, String)]) -> Vec<(String, String)> {
    let Some(port) = port else { return Vec::new() };
    let mut has_port = false;
    for (name, _) in given {
        if name == "PORT" {
            has_port = true;
        }
    }
    let mut env = Vec::new();
    if !has_port {
        env.push(("PORT".to_string(), port.to_string()));
    }
    env.push(("BENTO_PORT".to_string(), port.to_string()));
    env
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
