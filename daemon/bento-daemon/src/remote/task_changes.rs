//! A task's changes for the phone: its changed files with their state and
//! counts, and a file's diff as numbered lines with its code cut by kind, by
//! the same rules the desktop and the CLI draw from (`bento_review::changes`,
//! `bento_review::diff_lines`). The list and each file are asked for apart: all
//! the lines at once weighed megabytes. Read only: staging and committing stay
//! in the app.

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json, Response},
};
use bento_review::changes::changed_files;
use bento_review::diff_lines::{diff_lines, DiffLine, DiffLineKind};
use serde::Serialize;

use super::inventory::is_known_task;
use bento_syntax::{tokens, Token};
use super::{authorized, Auth, RemoteState};

/// A changed file of a task (`mobile/contract/task-changes.json`).
#[derive(Serialize)]
pub(super) struct TaskChange {
    pub(super) path: String,
    /// `untracked`, `staged + modified`, `staged` or `unstaged`.
    pub(super) state: String,
    pub(super) added: u32,
    pub(super) removed: u32,
}

/// One line of a file's diff (`mobile/contract/task-file.json`), numbered as
/// every client numbers it (a removed line has no `new_no`, an added one no
/// `old_no`), with its code cut into pieces by kind; a hunk line has none.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChangeLine {
    pub(super) kind: DiffLineKind,
    pub(super) old_no: Option<u64>,
    pub(super) new_no: Option<u64>,
    pub(super) text: String,
    pub(super) tokens: Vec<Token>,
}

impl ChangeLine {
    fn of(line: DiffLine, path: &str) -> ChangeLine {
        let tokens = if line.kind == DiffLineKind::Hunk { Vec::new() } else { tokens(&line.text, path) };
        ChangeLine { kind: line.kind, old_no: line.old_no, new_no: line.new_no, text: line.text, tokens }
    }
}

type Params = Query<std::collections::HashMap<String, String>>;

/// GET /api/tasks/changes?task=<folder>: the files the task has not committed.
pub(super) async fn changes_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    read_task(params.get("task").cloned(), |task| {
        let status = bento_review::status::status(task)?;
        Ok(Some(task_changes(&bento_review::status::worktree_diff(task)?, &status.raw)))
    })
    .await
}

/// GET /api/tasks/changes/file?task=<folder>&path=<file>: one file's diff.
pub(super) async fn file_handler(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>, Query(params): Params) -> Response {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let Some(path) = params.get("path").cloned() else {
        return (StatusCode::BAD_REQUEST, "missing path").into_response();
    };
    read_task(params.get("task").cloned(), move |task| Ok(file_lines(&bento_review::status::worktree_diff(task)?, &path))).await
}

/// Runs `read` on `task` off the async workers (it runs `git`), only for a task
/// of the projects shared with the app: a path from the network does not get
/// `git` run in any folder it names. None from `read` is a 404.
async fn read_task<T: Serialize + Send + 'static>(
    task: Option<String>,
    read: impl FnOnce(&str) -> Result<Option<T>, String> + Send + 'static,
) -> Response {
    let Some(task) = task else {
        return (StatusCode::BAD_REQUEST, "missing task").into_response();
    };
    let answer = tokio::task::spawn_blocking(move || {
        if !is_known_task(&task) {
            return Ok(None);
        }
        read(&task)
    })
    .await;
    match answer {
        Ok(Ok(Some(found))) => Json(found).into_response(),
        Ok(Ok(None)) => (StatusCode::NOT_FOUND, "not found").into_response(),
        Ok(Err(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// The files `patch` changes, stated as `porcelain` says.
fn task_changes(patch: &str, porcelain: &str) -> Vec<TaskChange> {
    let mut changes = Vec::new();
    for file in changed_files(patch, porcelain) {
        changes.push(TaskChange { path: file.path, state: file.state, added: file.added, removed: file.removed });
    }
    changes
}

/// The lines `patch` changes in `path`, but git's own header lines, which the
/// phone has no use for; None when `patch` does not change it.
fn file_lines(patch: &str, path: &str) -> Option<Vec<ChangeLine>> {
    let file = changed_files(patch, "").into_iter().find(|file| file.path == path)?;
    let mut lines = Vec::new();
    for line in diff_lines(&file.patch) {
        if line.kind == DiffLineKind::Header {
            continue;
        }
        lines.push(ChangeLine::of(line, path));
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_syntax::TokenKind;
    use serde_json::Value;

    const PATCH: &str = "diff --git a/src/login.ts b/src/login.ts\nindex 1..2 100644\n--- a/src/login.ts\n+++ b/src/login.ts\n@@ -1,2 +1,2 @@\n import { api } from './api'\n-const retries = 1\n+const retries = 3\n";

    fn contract(name: &str) -> Value {
        let path = format!("{}/../../mobile/contract/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn token(kind: TokenKind, text: &str) -> Token {
        Token { kind, text: text.into() }
    }

    fn line(kind: DiffLineKind, old_no: Option<u64>, new_no: Option<u64>, text: &str, tokens: Vec<Token>) -> ChangeLine {
        ChangeLine { kind, old_no, new_no, text: text.into(), tokens }
    }

    #[test]
    fn the_changed_files_come_without_their_lines_in_the_contract_shape() {
        // The lines are asked for file by file: all of them at once weighed megabytes.
        let changes = task_changes(PATCH, " M src/login.ts\n");

        assert_eq!(serde_json::to_value(changes).unwrap(), contract("task-changes.json"));
    }

    #[test]
    fn a_files_lines_have_the_contract_shape() {
        let retries = |n: &str| vec![token(TokenKind::Keyword, "const"), token(TokenKind::Plain, " retries = "), token(TokenKind::Number, n)];
        let lines = vec![
            line(DiffLineKind::Hunk, None, None, "@@ -1,2 +1,2 @@", vec![]),
            line(DiffLineKind::Removed, Some(2), None, "const retries = 1", retries("1")),
            line(DiffLineKind::Added, None, Some(2), "const retries = 3", retries("3")),
        ];

        assert_eq!(serde_json::to_value(lines).unwrap(), contract("task-file.json"));
    }

    #[test]
    fn a_files_lines_are_numbered_as_every_client_numbers_them_without_gits_header() {
        let lines = file_lines(PATCH, "src/login.ts").expect("the file is in the patch");

        let numbered: Vec<_> = lines.iter().map(|line| (line.kind, line.old_no, line.new_no)).collect();
        assert_eq!(numbered, [
            (DiffLineKind::Hunk, None, None),
            (DiffLineKind::Context, Some(1), Some(1)),
            (DiffLineKind::Removed, Some(2), None),
            (DiffLineKind::Added, None, Some(2)),
        ]);
    }

    #[test]
    fn the_code_comes_cut_into_pieces_by_kind_and_a_hunk_line_in_none() {
        let lines = file_lines(PATCH, "src/login.ts").expect("the file is in the patch");

        assert!(lines[0].tokens.is_empty(), "a hunk line is no code");
        let joined: String = lines[3].tokens.iter().map(|token| token.text.as_str()).collect();
        assert_eq!(joined, "const retries = 3");
        assert_eq!(lines[3].tokens[0], token(TokenKind::Keyword, "const"));
    }

    #[test]
    fn a_file_the_task_did_not_change_has_no_lines() {
        assert!(file_lines(PATCH, "src/other.ts").is_none());
    }
}
