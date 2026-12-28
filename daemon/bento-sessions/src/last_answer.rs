//! What an agent last said, read from the session it keeps on disk: Claude's
//! `<id>.jsonl` transcript, Codex's rollout. A review done in a terminal
//! ends with the agent's report as its last answer, so this is how the
//! report is found when the agent said it rather than saved it.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The text blocks of one message's `content`, joined.
fn texts(content: Option<&Value>, kind: &str) -> String {
    let mut text = String::new();
    let Some(Value::Array(blocks)) = content else { return text };
    for block in blocks {
        let is_text = block.get("type").and_then(Value::as_str) == Some(kind);
        if !is_text {
            continue;
        }
        text.push_str(block.get("text").and_then(Value::as_str).unwrap_or(""));
    }
    text
}

/// The last thing the assistant wrote in a Claude transcript. One answer can
/// span several entries of the same message: their text is put together.
pub fn claude_last_text(transcript: &str) -> Option<String> {
    let mut last_id: Option<String> = None;
    let mut last = String::new();
    for line in transcript.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let message = entry.get("message");
        let text = texts(message.and_then(|message| message.get("content")), "text");
        if text.is_empty() {
            continue;
        }
        let id = message.and_then(|message| message.get("id")).and_then(Value::as_str).map(String::from);
        let is_same_message = id.is_some() && id == last_id;
        if !is_same_message {
            last.clear();
        }
        last.push_str(&text);
        last_id = id;
    }
    let has_text = !last.trim().is_empty();
    has_text.then_some(last)
}

/// The last thing the assistant wrote in a Codex rollout.
pub fn codex_last_text(rollout: &str) -> Option<String> {
    let mut last = None;
    for line in rollout.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let Some(payload) = entry.get("payload") else { continue };
        let is_answer = payload.get("type").and_then(Value::as_str) == Some("message") && payload.get("role").and_then(Value::as_str) == Some("assistant");
        if !is_answer {
            continue;
        }
        let text = texts(payload.get("content"), "output_text");
        if !text.trim().is_empty() {
            last = Some(text);
        }
    }
    last
}

fn is_rollout_of(path: &Path, session_id: &str) -> bool {
    path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(session_id))
}

/// A Codex rollout by its session id, a few folders deep under `dir`.
fn codex_rollout(dir: &Path, session_id: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let found = match path.is_dir() {
            true => codex_rollout(&path, session_id, depth + 1),
            false => is_rollout_of(&path, session_id).then_some(path),
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// What `agent` last said in session `session_id`, if its session can be
/// read. OpenCode keeps no file this reads.
pub fn last_answer(agent: &str, session_id: &str, config_dir: Option<&str>) -> Option<String> {
    if !crate::running::is_safe_id(session_id) {
        return None;
    }
    let home = crate::home()?;
    match agent {
        "claude" => {
            let transcript = crate::claude_transcript(&crate::claude_root(&home, config_dir), session_id)?;
            claude_last_text(&std::fs::read_to_string(transcript).ok()?)
        }
        "codex" => {
            let rollout = codex_rollout(&home.join(".codex/sessions"), session_id, 0)?;
            codex_last_text(&std::fs::read_to_string(rollout).ok()?)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_s_last_answer_is_its_last_message_whole() {
        let transcript = [
            r#"{"type":"user","message":{"content":"revisa"}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Voy a leer."}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","name":"Read"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"**Veredicto:** "}]}}"#,
            r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"bien"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#,
        ]
        .join("\n");
        assert_eq!(claude_last_text(&transcript).as_deref(), Some("**Veredicto:** bien"));
    }

    #[test]
    fn a_transcript_without_an_answer_has_none() {
        assert_eq!(claude_last_text(r#"{"type":"user","message":{"content":"hola"}}"#), None);
        assert_eq!(claude_last_text("no es json"), None);
    }

    #[test]
    fn codex_s_last_answer_is_its_last_assistant_message() {
        let rollout = [
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"revisa"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"primero"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call","name":"shell"}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"**Veredicto:** mal"}]}}"#,
        ]
        .join("\n");
        assert_eq!(codex_last_text(&rollout).as_deref(), Some("**Veredicto:** mal"));
    }

    #[test]
    fn an_unsafe_session_id_reads_nothing() {
        assert_eq!(last_answer("claude", "../../etc/passwd", None), None);
        assert_eq!(last_answer("opencode", "abc", None), None);
    }
}
