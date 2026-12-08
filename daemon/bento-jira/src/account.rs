//! The Jira accounts, kept in `~/.config/bento/jira_accounts.json` (0600) and
//! shared by every client. Each has an id derived from its site. The legacy
//! single-account `jira.json` is migrated on first read.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraAccount"))]
pub struct Account {
    pub id: String,
    pub site: String,
    pub email: String,
    pub token: String,
}

/// A stable id from the site ("https://acme.atlassian.net/" → "acme.atlassian.net").
pub fn account_id(site: &str) -> String {
    site.trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_lowercase()
}

/// Bento's config folder, made if missing.
fn bento_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no home dir".to_string())?;
    let dir = PathBuf::from(home).join(".config").join("bento");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The accounts in Bento's config folder.
pub fn list() -> Result<Vec<Account>, String> {
    list_in(&bento_dir()?)
}

/// Adds the account, or replaces the one with the same site.
pub fn set(site: &str, email: &str, token: &str) -> Result<Account, String> {
    set_in(&bento_dir()?, site, email, token)
}

/// Removes the account with `id`; an error when there is none.
pub fn delete(id: &str) -> Result<(), String> {
    delete_in(&bento_dir()?, id)
}

fn write_accounts(path: &Path, accounts: &[Account]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(accounts).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    // The tokens are secrets: only the user reads the file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn list_in(dir: &Path) -> Result<Vec<Account>, String> {
    let path = dir.join("jira_accounts.json");
    if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        return serde_json::from_str(&raw).map_err(|e| e.to_string());
    }
    migrate_legacy(dir, &path)
}

/// The single account of the old `jira.json`, moved to the accounts file.
fn migrate_legacy(dir: &Path, path: &Path) -> Result<Vec<Account>, String> {
    #[derive(Deserialize)]
    struct Legacy {
        site: String,
        email: String,
        token: String,
    }
    let legacy_path = dir.join("jira.json");
    let Ok(raw) = fs::read_to_string(&legacy_path) else { return Ok(vec![]) };
    let Ok(legacy) = serde_json::from_str::<Legacy>(&raw) else { return Ok(vec![]) };
    if legacy.site.is_empty() {
        return Ok(vec![]);
    }
    let accounts = vec![Account { id: account_id(&legacy.site), site: legacy.site, email: legacy.email, token: legacy.token }];
    write_accounts(path, &accounts)?;
    let _ = fs::remove_file(&legacy_path);
    Ok(accounts)
}

pub fn set_in(dir: &Path, site: &str, email: &str, token: &str) -> Result<Account, String> {
    let mut accounts = list_in(dir)?;
    let account = Account { id: account_id(site), site: site.into(), email: email.into(), token: token.into() };
    match accounts.iter_mut().find(|a| a.id == account.id) {
        Some(existing) => *existing = account.clone(),
        None => accounts.push(account.clone()),
    }
    write_accounts(&dir.join("jira_accounts.json"), &accounts)?;
    Ok(account)
}

pub fn delete_in(dir: &Path, id: &str) -> Result<(), String> {
    let mut accounts = list_in(dir)?;
    let before = accounts.len();
    accounts.retain(|a| a.id != id);
    if accounts.len() == before {
        return Err(format!("account '{id}' not found"));
    }
    write_accounts(&dir.join("jira_accounts.json"), &accounts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_the_site_without_scheme_slash_or_case() {
        assert_eq!(account_id("https://acme.atlassian.net/"), "acme.atlassian.net");
        assert_eq!(account_id("http://self-hosted.example.com"), "self-hosted.example.com");
        assert_eq!(account_id("https://ACME.atlassian.net"), "acme.atlassian.net");
        assert_eq!(account_id("acme.atlassian.net"), "acme.atlassian.net");
    }

    #[test]
    fn an_account_is_added_replaced_by_site_and_deleted() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(list_in(dir.path()).expect("list").is_empty());
        set_in(dir.path(), "https://a.atlassian.net", "me@a", "t1").expect("set");
        set_in(dir.path(), "https://A.atlassian.net/", "me@a", "t2").expect("replace");
        let accounts = list_in(dir.path()).expect("list");
        assert_eq!(accounts.len(), 1, "same site, same account");
        assert_eq!(accounts[0].token, "t2");
        delete_in(dir.path(), "a.atlassian.net").expect("delete");
        assert!(list_in(dir.path()).expect("list").is_empty());
        assert!(delete_in(dir.path(), "a.atlassian.net").is_err(), "nothing left to delete");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_tokens() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        set_in(dir.path(), "https://a.atlassian.net", "me@a", "secret").expect("set");
        let mode = fs::metadata(dir.path().join("jira_accounts.json")).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn the_legacy_single_account_is_migrated_once() {
        let dir = tempfile::tempdir().expect("dir");
        fs::write(dir.path().join("jira.json"), r#"{"site":"https://old.atlassian.net","email":"e","token":"t"}"#).expect("legacy");
        let accounts = list_in(dir.path()).expect("list");
        assert_eq!(accounts[0].id, "old.atlassian.net");
        assert!(!dir.path().join("jira.json").exists());
        assert!(dir.path().join("jira_accounts.json").exists());
    }
}
