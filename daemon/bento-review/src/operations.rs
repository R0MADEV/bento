//! What was done to a task with git, newest first: each commit, push, sync,
//! rebase and restore, whether it worked and why not. It lived in one desktop
//! panel's localStorage, so what the CLI did to the same task left no trace.
//! Filed by the task's folder and not its branch: in the middle of a rebase
//! there is no branch to file it under.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many a task keeps: the older ones go.
const KEPT: usize = 100;
/// How much of what git said is kept, in characters.
const DETAIL_CHARS: usize = 500;
const HIDDEN: &str = "[hidden]";
/// What is written before a credential in git's own messages.
const CREDENTIAL_NAMES: [&str; 3] = ["token", "password", "authorization"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "lowercase")]
pub enum OperationStatus {
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct GitOperation {
    /// When it ended, in milliseconds since the epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    pub operation: String,
    pub status: OperationStatus,
    pub detail: String,
}

impl GitOperation {
    /// One that ended just now, its credentials hidden.
    pub fn now(operation: &str, status: OperationStatus, detail: &str) -> Self {
        let since_epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        Self { timestamp: since_epoch.as_millis() as u64, operation: operation.to_string(), status, detail: safe_detail(detail) }
    }
}

/// What was done to the task at `folder`, newest first.
pub fn list(folder: &str) -> Vec<GitOperation> {
    let Some(dir) = crate::store::store_dir("operations") else { return Vec::new() };
    list_in(&dir, folder)
}

pub fn record(folder: &str, operation: &str, status: OperationStatus, detail: &str) -> Result<(), String> {
    let dir = crate::store::store_dir("operations").ok_or("no home dir")?;
    record_in(&dir, folder, GitOperation::now(operation, status, detail))
}

pub fn clear(folder: &str) -> Result<(), String> {
    let dir = crate::store::store_dir("operations").ok_or("no home dir")?;
    clear_in(&dir, folder)
}

fn list_in(dir: &Path, folder: &str) -> Vec<GitOperation> {
    parse(&std::fs::read_to_string(path_in(dir, folder)).unwrap_or_default())
}

/// Added to what is on disk with every other client's kept: the desktop and
/// the daemon write the same file.
fn record_in(dir: &Path, folder: &str, done: GitOperation) -> Result<(), String> {
    bento_core::atomic::update(&path_in(dir, folder), |raw| {
        let mut operations = parse(raw);
        operations.insert(0, done);
        operations.truncate(KEPT);
        serde_json::to_string(&operations).map_err(|e| e.to_string())
    })
}

fn clear_in(dir: &Path, folder: &str) -> Result<(), String> {
    match std::fs::remove_file(path_in(dir, folder)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Nothing saved yet, or a broken file, reads as nothing done.
fn parse(raw: &str) -> Vec<GitOperation> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn path_in(dir: &Path, folder: &str) -> PathBuf {
    dir.join(format!("{}.json", crate::store::fnv1a(&task_of(folder))))
}

/// The task's own folder, for any folder inside it.
pub(crate) fn task_of(folder: &str) -> String {
    let as_given = folder.trim_end_matches('/').to_string();
    if !Path::new(folder).is_dir() {
        return as_given;
    }
    match crate::vcs::git_cmd(folder, &["rev-parse", "--show-toplevel"]) {
        Ok(top) => top.trim().to_string(),
        Err(_) => as_given,
    }
}

/// What git said, fit to be kept: no credentials in it, and not too long.
fn safe_detail(detail: &str) -> String {
    let hidden = hide_named_credentials(&crate::secrets::redact(detail));
    hidden.chars().take(DETAIL_CHARS).collect()
}

/// `token: abc`, `Password=abc`… with the value hidden.
fn hide_named_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((name, after)) = named_credential(rest) {
            out.push_str(name);
            out.push('=');
            out.push_str(HIDDEN);
            rest = after;
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The name `text` starts with when a credential follows it, and what comes
/// after that credential.
fn named_credential(text: &str) -> Option<(&str, &str)> {
    for name in CREDENTIAL_NAMES {
        let Some(start) = text.get(..name.len()) else { continue };
        if !start.eq_ignore_ascii_case(name) {
            continue;
        }
        let Some(value) = text[name.len()..].trim_start().strip_prefix([':', '=']) else { continue };
        let value = value.trim_start();
        if value.is_empty() {
            continue;
        }
        // A header's value is its whole line: `Bearer` is not the secret.
        let is_header = name == "authorization";
        let end = if is_header { value.find('\n') } else { value.find(char::is_whitespace) };
        let end = end.unwrap_or(value.len());
        return Some((start, &value[end..]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn done(operation: &str) -> GitOperation {
        GitOperation::now(operation, OperationStatus::Success, "ok")
    }

    fn names(operations: &[GitOperation]) -> Vec<&str> {
        let mut names = Vec::new();
        for operation in operations {
            names.push(operation.operation.as_str());
        }
        names
    }

    #[test]
    fn the_newest_comes_first_and_only_the_last_hundred_stay() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..=KEPT {
            record_in(dir.path(), "/code/task", done(&format!("push {n}"))).unwrap();
        }
        let kept = list_in(dir.path(), "/code/task");
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept[0].operation, format!("push {KEPT}"));
        assert_eq!(kept[KEPT - 1].operation, "push 1", "the first one went");
    }

    #[test]
    fn each_task_has_its_own_and_clearing_one_leaves_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        record_in(dir.path(), "/code/a", done("commit")).unwrap();
        record_in(dir.path(), "/code/b/", done("push")).unwrap();
        clear_in(dir.path(), "/code/a").unwrap();
        clear_in(dir.path(), "/code/never").unwrap();
        assert!(list_in(dir.path(), "/code/a").is_empty());
        assert_eq!(names(&list_in(dir.path(), "/code/b")), ["push"], "a trailing slash is the same task");
    }

    /// The CLI runs from wherever the terminal is, and halfway through a
    /// rebase the task is on no branch: it is the same task all along.
    #[test]
    fn a_task_is_the_same_from_a_folder_inside_it_and_on_no_branch() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo("operations");
        commit_file(&repo.0, "root\n", "root");
        let inside = repo.0.join("src");
        std::fs::create_dir_all(&inside).unwrap();
        record_in(dir.path(), repo.0.to_str().unwrap(), done("commit")).unwrap();
        run(&repo.0, &["checkout", "-q", "--detach"]);
        record_in(dir.path(), inside.to_str().unwrap(), done("rebase")).unwrap();
        assert_eq!(names(&list_in(dir.path(), repo.0.to_str().unwrap())), ["rebase", "commit"]);
    }

    #[test]
    fn a_broken_file_reads_as_nothing_done() {
        let dir = tempfile::tempdir().unwrap();
        record_in(dir.path(), "/code/a", done("commit")).unwrap();
        std::fs::write(path_in(dir.path(), "/code/a"), "{not json").unwrap();
        assert!(list_in(dir.path(), "/code/a").is_empty());
    }

    #[test]
    fn credentials_are_hidden_and_a_long_message_is_cut() {
        assert_eq!(safe_detail("push failed: Token = abc123 at origin"), "push failed: Token=[hidden] at origin");
        assert_eq!(safe_detail("password:hunter2"), "password=[hidden]");
        assert_eq!(safe_detail("token=a token=b"), "token=[hidden] token=[hidden]");
        assert_eq!(safe_detail("Authorization: Bearer abc.def\nrejected"), "Authorization=[hidden]\nrejected", "the scheme is not the secret");
        assert_eq!(safe_detail(&format!("bad ghp_{}", "a".repeat(36))), "bad [REDACTED]");
        assert_eq!(safe_detail("añadido el token nuevo"), "añadido el token nuevo", "only a value is hidden");
        assert_eq!(safe_detail(&"ñ".repeat(DETAIL_CHARS + 1)).chars().count(), DETAIL_CHARS);
    }
}
