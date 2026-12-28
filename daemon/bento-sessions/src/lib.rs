//! Agent sessions: where each agent keeps them, which can be resumed and with
//! what command, plus the scrollback Bento keeps on its own. No UI and no
//! tauri: used by the agents panel, the daemon and the CLI.

use std::path::{Path, PathBuf};

use serde::Serialize;

mod last_answer;
mod registry;
mod running;
mod scrollback;
pub use registry::{load_records, needs_session_lookup, registry_path, resumable_in_place, resume_command, resume_folder, ResumeRefusal, resume_line, resume_line_for_shell, save_records, updated_record, verified_resume_line, AgentRecord};
pub use last_answer::last_answer;
pub use running::{running_agent, RunningAgent};
pub use scrollback::{chat_load, chat_save, history_clear, history_load, history_save};

/// Slack for the drift between the clock of whoever launches the agent and the
/// disk timestamps.
const SINCE_SKEW_MS: u64 = 3_000;

/// A session that can be resumed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub agent: String,
    pub id: String,
    /// Last modification in milliseconds since epoch; 0 if it couldn't be read.
    pub updated_at: u64,
}

fn home() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

/// What Claude Code names the project folder inside
/// ~/.claude/projects: every `/` and every `.` become `-`, the leading slash
/// included (`/Users/x` → `-Users-x`). The leading slash is NOT dropped.
fn claude_project_dir(root: &Path, cwd: &str) -> PathBuf {
    root.join("projects").join(cwd.replace(['/', '.'], "-"))
}

/// Where Claude keeps its data: `CLAUDE_CONFIG_DIR` when set, else ~/.claude.
fn claude_root(home: &Path, config_dir: Option<&str>) -> PathBuf {
    config_dir.map_or_else(|| home.join(".claude"), PathBuf::from)
}

fn modified_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_millis() as u64)
        .unwrap_or(0)
}

/// Whether the Claude session file is still on disk. Checked before
/// `--resume` so as not to hit a "No conversation found".
pub fn claude_session_exists(cwd: &str, session_id: &str, config_dir: Option<&str>) -> bool {
    let Some(home) = home() else { return false };
    claude_project_dir(&claude_root(&home, config_dir), cwd)
        .join(format!("{session_id}.jsonl"))
        .exists()
}

/// The folder a Claude conversation is filed under, wherever that is. Claude
/// files it by the folder it is working in, which is not always the one its
/// terminal was opened in, and `--resume` only finds it from that folder.
pub fn claude_session_folder(session_id: &str, config_dir: Option<&str>) -> Option<String> {
    claude_session_folder_in(&claude_root(&home()?, config_dir), session_id)
}

fn claude_session_folder_in(root: &Path, session_id: &str) -> Option<String> {
    use std::io::BufRead;

    if !running::is_safe_id(session_id) {
        return None;
    }
    let transcript = claude_transcript(root, session_id)?;
    let project = transcript.parent()?.to_path_buf();
    // Each line records the folder it was written in; the one this project
    // folder is named after is the one to resume from.
    for line in std::io::BufReader::new(std::fs::File::open(&transcript).ok()?).lines() {
        // An unreadable line ends the reading, as `map_while(Result::ok)` did.
        let Ok(line) = line else { break };
        let Some(cwd) = line_cwd(&line) else { continue };
        if claude_project_dir(root, &cwd) != project {
            continue;
        }
        return Some(cwd);
    }
    None
}

/// The `<id>.jsonl` file of a session, in whichever project folder has it.
fn claude_transcript(root: &Path, session_id: &str) -> Option<PathBuf> {
    for project in std::fs::read_dir(root.join("projects")).ok()?.flatten() {
        let path = project.path().join(format!("{session_id}.jsonl"));
        if !path.is_file() {
            continue;
        }
        return Some(path);
    }
    None
}

/// The folder a transcript line says it was written in.
fn line_cwd(line: &str) -> Option<String> {
    let entry: serde_json::Value = serde_json::from_str(line).ok()?;
    Some(entry.get("cwd")?.as_str()?.to_string())
}

/// The Claude sessions of a directory, newest to oldest.
pub fn claude_sessions(cwd: &str, config_dir: Option<&str>) -> Vec<Session> {
    let Some(home) = home() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(claude_project_dir(&claude_root(&home, config_dir), cwd)) else {
        return Vec::new();
    };
    let mut sessions: Vec<Session> = Vec::new();
    for entry in entries.flatten() {
        let Some(session) = claude_session(&entry.path()) else { continue };
        sessions.push(session);
    }
    sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    sessions
}

/// A Claude session out of its `<id>.jsonl` transcript; none for any other file.
fn claude_session(path: &Path) -> Option<Session> {
    let id = path.file_stem()?.to_str()?.to_string();
    let is_transcript = path.extension()?.to_str()? == "jsonl";
    if !is_transcript {
        return None;
    }
    Some(Session { agent: "claude".into(), id, updated_at: modified_ms(path) })
}

/// Removes the Codex thread-writer lock so `codex resume` can carry on.
/// Codex writes ~/.codex/thread-writer-locks/<id>.lock while the
/// session is alive and doesn't delete it if it's killed from outside (for
/// example, Bento closing the PTY). Without this, the next `codex resume` fails
/// with "thread already has an active writer".
pub fn codex_clear_lock(session_id: &str) {
    let Some(home) = home() else { return };
    let lock = home
        .join(".codex/thread-writer-locks")
        .join(format!("{session_id}.lock"));
    let _ = std::fs::remove_file(lock);
}

/// Whether the rollout of that Codex session exists on disk. Codex only writes it
/// with the first message, so a freshly launched (or empty) session may not be
/// there yet: checking avoids `codex resume <id>` failing with "No saved
/// session found with ID". Rollouts live in
/// ~/.codex/sessions/YYYY/MM/DD/rollout-<ts>-<uuid>.jsonl (uuid = id).
pub fn codex_session_exists(session_id: &str) -> bool {
    let Some(home) = home() else { return false };
    dir_has_session(&home.join(".codex/sessions"), session_id, 0)
}

fn dir_has_session(dir: &Path, session_id: &str, depth: usize) -> bool {
    // sessions/YYYY/MM/DD/rollout-*.jsonl → 4 levels are enough; the walk is
    // bounded so it doesn't sweep half the disk if the layout changes.
    if depth > 4 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if dir_has_session(&path, session_id, depth + 1) {
                return true;
            }
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains(session_id))
        {
            return true;
        }
    }
    false
}

fn opencode_db() -> Option<PathBuf> {
    let path = home()?.join(".local/share/opencode/opencode.db");
    path.exists().then_some(path)
}

fn opencode_query(sql: &str, params: &[&dyn rusqlite::ToSql]) -> Option<Vec<(String, u64)>> {
    let connection = rusqlite::Connection::open_with_flags(
        opencode_db()?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let mut statement = connection.prepare(sql).ok()?;
    let rows = statement
        .query_map(params, |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1).unwrap_or(0) as u64))
        })
        .ok()?
        .flatten()
        .collect();
    Some(rows)
}

/// The most recent OpenCode session created at or after `since_ms` for a
/// directory. Claude and Codex report their id over Bento's socket (their herdr
/// hooks); OpenCode has no hook, so its session is found by creation date: a
/// new session is *created* right after launching it, whereas another agent
/// already running in the same directory is only *modified*.
pub fn find_opencode_session(cwd: &str, since_ms: u64, exclude: &[String]) -> Option<String> {
    let floor = since_ms.saturating_sub(SINCE_SKEW_MS);
    let rows = opencode_query(
        "SELECT id, time_created FROM session \
         WHERE directory = ?1 AND time_archived IS NULL AND time_created >= ?2 \
         ORDER BY time_created DESC LIMIT 20",
        rusqlite::params![cwd, floor],
    )?;
    for (id, _) in rows {
        if exclude.contains(&id) {
            continue;
        }
        return Some(id);
    }
    None
}

/// The OpenCode sessions of a directory, newest to oldest.
pub fn opencode_sessions(cwd: &str) -> Vec<Session> {
    opencode_query(
        "SELECT id, time_updated FROM session \
         WHERE directory = ?1 AND time_archived IS NULL \
         ORDER BY time_updated DESC LIMIT 50",
        rusqlite::params![cwd],
    )
    .unwrap_or_default()
    .into_iter()
    .map(|(id, updated_at)| Session { agent: "opencode".into(), id, updated_at })
    .collect()
}

/// Everything that can be resumed in a directory, most recent first.
/// Codex isn't left out on a whim: its rollouts don't store the directory, so
/// there's no way to know which ones belong here.
pub fn list(cwd: &str, claude_config_dir: Option<&str>) -> Vec<Session> {
    let mut sessions = claude_sessions(cwd, claude_config_dir);
    sessions.extend(opencode_sessions(cwd));
    sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_claude_project_dir_is_encoded_the_way_claude_names_it() {
        // The bug that broke resume for hours: the leading slash
        // survives as a dash. Dropping it pointed to a nonexistent folder →
        // "session not found" → new session on resume.
        assert_eq!(
            claude_project_dir(Path::new("/home/x/.claude"), "/Users/romangomez"),
            PathBuf::from("/home/x/.claude/projects/-Users-romangomez"),
        );
        // macOS temp dirs: /var/folders/wq/b7t.ffxd/T
        assert_eq!(
            claude_project_dir(Path::new("/h/.claude"), "/var/folders/wq/b7t.ffxd/T"),
            PathBuf::from("/h/.claude/projects/-var-folders-wq-b7t-ffxd-T"),
        );
    }

    // An alias like `CLAUDE_CONFIG_DIR=~/.claude-pro claude` stores the
    // sessions in that folder, not in ~/.claude.
    #[test]
    fn the_claude_root_follows_its_config_dir() {
        let home = Path::new("/home/x");
        assert_eq!(claude_root(home, Some("/home/x/.claude-pro")), PathBuf::from("/home/x/.claude-pro"));
        assert_eq!(claude_root(home, None), PathBuf::from("/home/x/.claude"));
    }

    #[test]
    fn claude_sessions_are_listed_from_its_config_dir() {
        let root = std::env::temp_dir().join(format!("bento-claude-{}", std::process::id()));
        let project = claude_project_dir(&root, "/repo/app");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("abc-123.jsonl"), b"{}").unwrap();

        let sessions = claude_sessions("/repo/app", root.to_str());
        let ids: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        assert_eq!(ids, ["abc-123"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    // Claude files a conversation under the folder it is working in, which is
    // not always the one its terminal was opened in: looking only there found
    // nothing and the agent came back as a new, empty conversation.
    #[test]
    fn a_claude_session_is_found_in_whatever_folder_it_was_filed_under() {
        let root = std::env::temp_dir().join(format!("bento-claude-folder-{}", std::process::id()));
        let project = claude_project_dir(&root, "/repo/app");
        std::fs::create_dir_all(&project).unwrap();
        let lines = concat!(
            r#"{"type":"summary","summary":"x"}"#, "\n",
            r#"{"type":"user","cwd":"/somewhere/else","message":{}}"#, "\n",
            r#"{"type":"user","cwd":"/repo/app","message":{}}"#, "\n",
        );
        std::fs::write(project.join("abc-123.jsonl"), lines).unwrap();

        assert_eq!(claude_session_folder_in(&root, "abc-123").as_deref(), Some("/repo/app"));
        assert_eq!(claude_session_folder_in(&root, "missing-1"), None);
        // The id ends up in a path: nothing that could walk out of the folder.
        assert_eq!(claude_session_folder_in(&root, "../abc-123"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_codex_session_is_found_by_uuid_in_a_nested_rollout_filename() {
        let tmp = std::env::temp_dir().join(format!("bento-codex-{}", std::process::id()));
        let day = tmp.join("2026/08/10");
        std::fs::create_dir_all(&day).unwrap();
        let id = "029da883-ba90-4730-a76b-7a2ecfe4168c";
        std::fs::write(day.join(format!("rollout-2026-08-10T12-00-00-{id}.jsonl")), b"{}").unwrap();

        assert!(dir_has_session(&tmp, id, 0));
        assert!(!dir_has_session(&tmp, "deadbeef-0000-0000-0000-000000000000", 0));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_missing_sessions_dir_is_false_and_not_a_panic() {
        assert!(!dir_has_session(Path::new("/no/such/codex/sessions"), "any-id", 0));
    }
}
