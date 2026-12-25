//! What a terminal is called and which id it gets, and which inherited
//! variables it must not see.

use std::sync::atomic::{AtomicU64, Ordering};

/// Variables that mark a process as living inside someone else's session: a
/// herdr pane, or a shell that Claude Code is running. A Bento terminal is
/// neither, so they must not leak in when Bento itself was started from one —
/// with Claude Code's, every `claude` in Bento would take itself for a child of
/// that session and stop saving its conversation. Settings such as
/// `CLAUDE_CONFIG_DIR` are the user's choice and stay.
pub(super) fn is_foreign_session_var(key: &str) -> bool {
    let is_herdr_pane = key.starts_with("HERDR_");
    let is_claude_code_session = key == "CLAUDECODE" || key == "CLAUDE_PID" || key.starts_with("CLAUDE_CODE_");
    is_herdr_pane || is_claude_code_session
}

/// A generated id that no terminal is using. A restored terminal keeps the id
/// it had, so the counter alone could hand out one that is already taken.
pub(super) fn next_free_id(counter: &AtomicU64, is_taken: impl Fn(&str) -> bool) -> String {
    loop {
        let id = format!("pty-{}", counter.fetch_add(1, Ordering::SeqCst) + 1);
        if !is_taken(&id) {
            return id;
        }
    }
}

/// What a freshly opened terminal is called. Whoever opens it can say —the
/// desktop sends the panel's or the agent's name—, and otherwise the
/// directory it's in beats its identifier: `bento` tells you where you are,
/// `pty-19` and `pty-mobile-233d02e8` say nothing.
pub(super) fn default_title(requested: Option<String>, cwd: &str, id: &str) -> String {
    if let Some(title) = requested.filter(|t| !t.trim().is_empty()) {
        return title;
    }
    std::path::Path::new(cwd)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string())
}
