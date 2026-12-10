//! What each `tasks.*` request does to a task with git, filed in the task's
//! operations log (`bento_review::operations`), where the desktop shows it.

use super::Request;
use bento_review::operations::{record, OperationStatus};

/// `result` as it came, with what was attempted filed. A log that cannot be
/// written does not undo what git already did.
pub(super) fn logged<T>(req: &Request, result: Result<T, String>) -> Result<T, String> {
    let (Some(cwd), Some((operation, detail))) = (&req.cwd, operation_of(req)) else { return result };
    let _ = match &result {
        Ok(_) => record(cwd, operation, OperationStatus::Success, &detail),
        Err(error) => record(cwd, operation, OperationStatus::Error, error),
    };
    result
}

/// The operation a request asks for and what it is about; none for those that
/// only read.
fn operation_of(req: &Request) -> Option<(&'static str, String)> {
    let forced = req.force.unwrap_or(false);
    let data = req.data.clone().unwrap_or_default();
    match req.cmd.as_str() {
        "tasks.commit" if forced => Some(("commit --amend", data)),
        "tasks.commit" => Some(("commit", data)),
        "tasks.push" if forced => Some(("push --force-with-lease", String::new())),
        "tasks.push" => Some(("push", String::new())),
        "tasks.sync" => Some(("sync", String::new())),
        "tasks.rebase" => Some(("rebase", req.base.clone().unwrap_or_default())),
        "tasks.rebase_continue" => Some(("rebase --continue", String::new())),
        "tasks.rebase_abort" => Some(("rebase --abort", String::new())),
        "tasks.restore" => Some(("restore", data)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn named(request: Value) -> Option<(&'static str, String)> {
        operation_of(&serde_json::from_value(request).expect("request"))
    }

    fn about(operation: &'static str, detail: &str) -> Option<(&'static str, String)> {
        Some((operation, detail.to_string()))
    }

    #[test]
    fn what_changes_a_task_is_named_as_git_names_it() {
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.commit", "data": "fix: x" })), about("commit", "fix: x"));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.commit", "data": "fix: x", "force": true })), about("commit --amend", "fix: x"));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.push" })), about("push", ""));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.push", "force": true })), about("push --force-with-lease", ""));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.sync" })), about("sync", ""));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.rebase", "base": "main" })), about("rebase", "main"));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.rebase_continue" })), about("rebase --continue", ""));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.rebase_abort" })), about("rebase --abort", ""));
        assert_eq!(named(json!({ "id": "1", "cmd": "tasks.restore", "data": "refs/b/1" })), about("restore", "refs/b/1"));
    }

    #[test]
    fn what_only_reads_is_not_an_operation() {
        for cmd in ["tasks.list", "tasks.status", "tasks.rebase_status", "tasks.backups", "tasks.fixup"] {
            assert_eq!(named(json!({ "id": "1", "cmd": cmd })), None, "{cmd}");
        }
    }
}
