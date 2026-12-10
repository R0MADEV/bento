//! What was chosen last in Jira, shared by every client: the account in use
//! and, for each account, the board it was showing (or none: the account's own
//! open issues). The desktop, the CLI and the phone open on it and keep it
//! here, so changing the board in one changes it in the others.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::board::AgileBoard;

#[derive(Default, Serialize, Deserialize)]
struct Choice {
    account: Option<String>,
    /// By account id; an account missing here shows its open issues.
    boards: BTreeMap<String, AgileBoard>,
}

fn file() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".bento").join("jira-choice.json"))
}

fn read_in(path: &Path) -> Choice {
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

/// The account used last, if any was.
pub fn last_account_in(path: &Path) -> Option<String> {
    read_in(path).account
}

/// The board `account` was showing; None is its own open issues.
pub fn board_in(path: &Path, account: &str) -> Option<AgileBoard> {
    read_in(path).boards.remove(account)
}

/// `account` is now the one in use, showing `board` (None: its open issues).
/// Every client writes this file, so the change is made from what is on disk
/// with the others waiting, and lands whole (`bento_core::atomic::update`).
pub fn choose_in(path: &Path, account: &str, board: Option<&AgileBoard>) -> Result<(), String> {
    bento_core::atomic::update(path, |raw| {
        let mut choice: Choice = serde_json::from_str(raw).unwrap_or_default();
        choice.account = Some(account.to_string());
        match board {
            Some(board) => choice.boards.insert(account.to_string(), board.clone()),
            None => choice.boards.remove(account),
        };
        serde_json::to_string_pretty(&choice).map_err(|e| e.to_string())
    })
}

/// The account every client opens on, out of `accounts` (their ids): the
/// one used last while it is still saved, else the first.
pub fn opening_in<'a>(path: &Path, accounts: &[&'a str]) -> Option<&'a str> {
    let last = last_account_in(path);
    for account in accounts {
        let is_last = last.as_deref() == Some(*account);
        if is_last {
            return Some(account);
        }
    }
    accounts.first().copied()
}

/// The same, out of the saved accounts.
pub fn opening_of(accounts: &[crate::account::Account]) -> Option<&str> {
    let mut ids = Vec::new();
    for account in accounts {
        ids.push(account.id.as_str());
    }
    opening(&ids)
}

pub fn opening<'a>(accounts: &[&'a str]) -> Option<&'a str> {
    let Some(path) = file() else { return accounts.first().copied() };
    opening_in(&path, accounts)
}

pub fn board(account: &str) -> Option<AgileBoard> {
    board_in(&file()?, account)
}

pub fn choose(account: &str, board: Option<&AgileBoard>) -> Result<(), String> {
    let path = file().ok_or_else(|| "no home dir".to_string())?;
    choose_in(&path, account, board)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::AgileBoard;

    fn scratch() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    fn comms() -> AgileBoard {
        AgileBoard { id: 12, name: "COMMS DEV open sprints".into() }
    }

    #[test]
    fn every_client_opens_on_the_last_account_used_else_the_first() {
        let dir = scratch();
        let path = dir.path().join("jira-choice.json");

        assert_eq!(opening_in(&path, &["acme", "other"]), Some("acme"), "nothing chosen yet");
        choose_in(&path, "other", None).unwrap();
        assert_eq!(opening_in(&path, &["acme", "other"]), Some("other"));
        assert_eq!(opening_in(&path, &["acme"]), Some("acme"), "the last one is no longer saved");
        assert_eq!(opening_in(&path, &[]), None);
    }

    #[test]
    fn nothing_chosen_yet_is_no_account_and_the_accounts_open_issues() {
        let dir = scratch();
        let path = dir.path().join("jira-choice.json");

        assert_eq!(last_account_in(&path), None);
        assert_eq!(board_in(&path, "acme"), None);
    }

    #[test]
    fn each_account_keeps_its_board_and_the_last_one_used_is_remembered() {
        let dir = scratch();
        let path = dir.path().join("nested").join("jira-choice.json");

        choose_in(&path, "acme", Some(&comms())).unwrap();
        choose_in(&path, "other", None).unwrap();

        assert_eq!(board_in(&path, "acme"), Some(comms()));
        assert_eq!(board_in(&path, "other"), None, "its own open issues");
        assert_eq!(last_account_in(&path), Some("other".to_string()));
    }

    #[test]
    fn going_back_to_the_open_issues_forgets_the_board() {
        let dir = scratch();
        let path = dir.path().join("jira-choice.json");
        choose_in(&path, "acme", Some(&comms())).unwrap();

        choose_in(&path, "acme", None).unwrap();

        assert_eq!(board_in(&path, "acme"), None);
    }

    #[test]
    fn a_file_that_does_not_read_is_nothing_chosen() {
        let dir = scratch();
        let path = dir.path().join("jira-choice.json");
        std::fs::write(&path, "not json").unwrap();

        assert_eq!(last_account_in(&path), None);
    }

    /// The desktop, the CLI and the phone (through the daemon) choose at the
    /// same time: each one's board is kept, none wipes the others.
    #[test]
    fn choices_made_at_the_same_time_are_all_kept() {
        let dir = scratch();
        let path = dir.path().join("jira-choice.json");
        let mut writers = Vec::new();
        for n in 0..8u64 {
            let path = path.clone();
            writers.push(std::thread::spawn(move || choose_in(&path, &format!("acct-{n}"), Some(&AgileBoard { id: n, name: format!("b{n}") }))));
        }
        for writer in writers {
            writer.join().unwrap().expect("every choice is saved");
        }

        for n in 0..8u64 {
            assert_eq!(board_in(&path, &format!("acct-{n}")).map(|board| board.id), Some(n));
        }
    }
}
