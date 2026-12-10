//! Which GitHub account to talk to in each project.
//!
//! `gh` has one active account and it's global: it doesn't change with the
//! folder, even though git does. In a repository from another organisation
//! that answers "doesn't exist" —GitHub doesn't tell apart what isn't there
//! from what you can't see—, and there are no PRs to review until you switch
//! accounts by hand.
//!
//! Here the accounts `gh` already has stored are tried and the one that works
//! for that repository is remembered. The token is never stored: it's
//! requested from `gh` on the spot and travels only in the child process's
//! environment.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// What GitHub says when the repository doesn't exist or the account that
/// asked can't see it. It's the same on purpose: showing which private
/// ones exist would leak them.
pub(crate) fn is_not_visible(error: &str) -> bool {
    // Two ways of saying the same thing depending on where you ask: GraphQL
    // —what `gh pr list` uses— says it in words, and the REST API answers a
    // bare 404. Looking only at the first left out the comments, the
    // checks and everything that writes.
    error.contains("Could not resolve to a Repository") || error.contains("HTTP 404")
}

/// The accounts `gh auth status` lists, the active one first: if the active
/// one works there's nothing to try.
pub(crate) fn accounts_in(status: &str) -> Vec<String> {
    let mut accounts = Vec::new();
    let mut active = None;
    for line in status.lines() {
        if let Some(name) = line.split("Logged in to").nth(1).and_then(account_name) {
            accounts.push(name);
            continue;
        }
        // "Active account: true" comes right below its own.
        if line.contains("Active account: true") {
            active = accounts.last().cloned();
        }
    }
    if let Some(active) = active {
        accounts.retain(|a| *a != active);
        accounts.insert(0, active);
    }
    accounts
}

fn account_name(rest: &str) -> Option<String> {
    rest.split("account ").nth(1)?.split_whitespace().next().map(str::to_string)
}

/// The ones left to try: all but the one that just failed. With a
/// single account —the normal case— that's none, and not one more call is made.
pub(crate) fn others(accounts: &[String], failed: &str) -> Vec<String> {
    let mut left = Vec::new();
    for account in accounts {
        if account == failed {
            continue;
        }
        left.push(account.clone());
    }
    left
}

/// The account already known to work in this project.
pub(crate) fn remembered(cwd: &str) -> Option<String> {
    known().lock().ok()?.get(cwd).cloned()
}

/// Remembers it, so the other calls for that project —the PR's diff,
/// the comments, the review— use the same one without looking it up again.
pub(crate) fn remember(cwd: &str, account: &str) {
    if let Ok(mut map) = known().lock() {
        map.insert(cwd.to_string(), account.to_string());
    }
}

fn known() -> &'static Mutex<HashMap<String, String>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    KNOWN.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_active_account_is_tried_first() {
        // Trying in listing order would start with the one that already failed.
        let status = "github.com\n  ✓ Logged in to github.com account R0MADEV (keyring)\n  - Active account: false\n  ✓ Logged in to github.com account R0MANDEV (keyring)\n  - Active account: true\n";

        assert_eq!(super::accounts_in(status), vec!["R0MANDEV", "R0MADEV"]);
    }

    #[test]
    fn every_logged_in_account_is_listed() {
        let status = "  ✓ Logged in to github.com account uno (keyring)\n  ✓ Logged in to github.com account dos (keyring)\n";

        assert_eq!(super::accounts_in(status), vec!["uno", "dos"]);
    }

    #[test]
    fn nothing_logged_in_is_no_accounts() {
        assert!(super::accounts_in("You are not logged into any GitHub hosts").is_empty());
    }

    #[test]
    fn only_the_not_visible_error_is_worth_retrying_with_another_account() {
        // Retrying with another account an error that isn't about access only adds
        // calls and muddles the final message.
        assert!(super::is_not_visible("GraphQL: Could not resolve to a Repository with the name 'x/y'."));
        assert!(super::is_not_visible("gh: Not Found (HTTP 404)"), "la API REST lo dice así");
        assert!(!super::is_not_visible("gh: command not found"));
        assert!(!super::is_not_visible("fatal: not a git repository"));
    }

    #[test]
    fn the_account_that_already_failed_is_not_tried_again() {
        // With a single account —the normal case— there's nothing to try:
        // repeating it is one extra call on every keypress, and the result is
        // already known.
        let one = vec!["R0MADEV".to_string()];
        assert!(super::others(&one, "R0MADEV").is_empty());

        let two = vec!["R0MADEV".to_string(), "R0MANDEV".to_string()];
        assert_eq!(super::others(&two, "R0MADEV"), vec!["R0MANDEV"]);
    }

    #[test]
    fn what_worked_for_a_project_is_remembered_for_the_next_call() {
        super::remember("/tmp/proyecto-x", "R0MANDEV");

        assert_eq!(super::remembered("/tmp/proyecto-x").as_deref(), Some("R0MANDEV"));
        assert_eq!(super::remembered("/tmp/otro"), None);
    }
}
