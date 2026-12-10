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
/// Written to a sibling file and renamed over the old one, so a client that
/// reads meanwhile never sees half of it.
pub fn choose_in(path: &Path, account: &str, board: Option<&AgileBoard>) -> Result<(), String> {
    let mut choice = read_in(path);
    choice.account = Some(account.to_string());
    match board {
        Some(board) => choice.boards.insert(account.to_string(), board.clone()),
        None => choice.boards.remove(account),
    };
    let raw = serde_json::to_string_pretty(&choice).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let sibling = path.with_extension("json.tmp");
    std::fs::write(&sibling, raw).map_err(|e| e.to_string())?;
    std::fs::rename(&sibling, path).map_err(|e| e.to_string())
}

pub fn last_account() -> Option<String> {
    last_account_in(&file()?)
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
}
