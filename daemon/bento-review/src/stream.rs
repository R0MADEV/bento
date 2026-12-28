//! Reading the daemon's review stream back into events.
//!
//! The daemon flattens a review into one text stream with control markers in
//! `[BRACKETS]`; every client has to turn that back into events. Parsing it
//! lived in the CLI, so the desktop app would have had to copy it — and a
//! second copy of a wire format is how the two stop agreeing on it.

/// One line of the daemon's review stream, told apart from report text. A
/// client that takes JSON (the phone's event stream) gets it already typed,
/// `{"kind": "...", "value": ...}`, instead of parsing the markers again.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum StreamLine {
    /// Stage `index` of `total` starting: the agent running it and the
    /// stage's own label.
    Batch { index: usize, total: usize, agent: String, label: String },
    /// The final verification pass.
    Synthesis,
    /// The session that can be resumed to ask follow-up questions.
    Session { agent: String, id: String },
    /// Which run this is: the id the daemon files the review under.
    Run(String),
    /// What the agent is doing right now.
    Tool(String),
    Error(String),
    /// The finished review as one document, built by the engine. It replaces
    /// whatever the client had assembled from the chunks: that is the whole
    /// point of building it once.
    Document(String),
    Done,
    /// Report text, to be shown as-is.
    Text(String),
}

/// Classifies one line. Anything unrecognised is report text: a marker that
/// gained a field must not silently vanish from the report.
pub fn parse_stream_line(line: &str) -> StreamLine {
    if line == "[SYNTHESIS]" {
        return StreamLine::Synthesis;
    }
    if line == "[DONE]" {
        return StreamLine::Done;
    }
    // The document is the only marker with a body of its own, and that body
    // is markdown with newlines in it.
    if let Some(document) = line.strip_prefix(DOCUMENT) {
        return StreamLine::Document(document.to_string());
    }
    if let Some(rest) = bracketed(line, "[BATCH:") {
        return batch_of(rest).unwrap_or_else(|| StreamLine::Text(line.to_string()));
    }
    if let Some(id) = bracketed(line, "[RUN:") {
        return StreamLine::Run(id.to_string());
    }
    if let Some(rest) = bracketed(line, "[SESSION:") {
        if let Some((agent, id)) = rest.split_once(':') {
            return StreamLine::Session { agent: agent.to_string(), id: id.to_string() };
        }
        return StreamLine::Text(line.to_string());
    }
    if let Some(message) = line.strip_prefix("[ERROR] ") {
        return StreamLine::Error(message.to_string());
    }
    // Tools are progress, not report: they show what the agent is looking at
    // without ending up in the review text.
    if let Some(tool) = line.strip_prefix("[TOOL] ") {
        return StreamLine::Tool(tool.to_string());
    }
    StreamLine::Text(line.to_string())
}

/// An engine event as a line of the stream: the writing half of the format
/// `parse_stream_line` reads, kept beside it so the two cannot disagree.
pub fn line_of(event: &crate::engine::ReviewEvent) -> String {
    use crate::engine::ReviewEvent;
    match event {
        ReviewEvent::Content(text) => text.clone(),
        ReviewEvent::Tool(tool) => format!("[TOOL] {tool}"),
        ReviewEvent::Batch { index, total, agent, label } => format!("[BATCH:{index}/{total}:{agent}:{label}]"),
        ReviewEvent::Synthesis => "[SYNTHESIS]".to_string(),
        ReviewEvent::Session { agent, id } => format!("[SESSION:{agent}:{id}]"),
        ReviewEvent::Error(message) => format!("[ERROR] {message}"),
        ReviewEvent::Document(document) => document_line(document),
        ReviewEvent::Done => DONE.to_string(),
    }
}

/// The line that ends a stream: the review or the answer is complete.
pub const DONE: &str = "[DONE]";

/// What the line carrying a review's report starts with; its body follows.
const DOCUMENT: &str = "[DOCUMENT]\n";

/// The line that carries `document`, a review's report.
pub fn document_line(document: &str) -> String {
    format!("{DOCUMENT}{document}")
}

/// Whether `line` carries a review's report.
pub fn is_document_line(line: &str) -> bool {
    line.starts_with(DOCUMENT)
}

/// The line that names the run, first of its stream.
pub fn run_line(id: &str) -> String {
    format!("[RUN:{id}]")
}

/// One line of the daemon's IPC socket while a review stream runs: a piece
/// of the stream, its end, the daemon refusing the request, or anything else
/// on the connection (the ack).
#[derive(Debug, PartialEq, Eq)]
pub enum IpcLine {
    Stream(StreamLine),
    End,
    /// The request was refused: no stream follows.
    Refused(String),
    Other,
}

/// Reads one IPC line (`review.output` / `review.done` events), so the CLI
/// and the desktop app take the same envelope apart the same way.
pub fn parse_ipc_line(line: &str) -> IpcLine {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else { return IpcLine::Other };
    if value.get("ok").and_then(serde_json::Value::as_bool) == Some(false) {
        let reason = value.get("error").and_then(serde_json::Value::as_str).unwrap_or("daemon error");
        return IpcLine::Refused(reason.to_string());
    }
    match value.get("event").and_then(serde_json::Value::as_str) {
        Some("review.done") => IpcLine::End,
        Some("review.output") => match value.get("data").and_then(serde_json::Value::as_str) {
            Some(data) => IpcLine::Stream(parse_stream_line(data)),
            None => IpcLine::Other,
        },
        _ => IpcLine::Other,
    }
}

/// A stage marker's body, "index/total:agent:label". The label may contain
/// colons of its own, so only the counts and the agent are split off.
fn batch_of(body: &str) -> Option<StreamLine> {
    let (counts, rest) = body.split_once(':')?;
    let (agent, label) = rest.split_once(':')?;
    let (index, total) = counts.split_once('/')?;
    Some(StreamLine::Batch {
        index: index.parse().ok()?,
        total: total.parse().ok()?,
        agent: agent.to_string(),
        label: label.to_string(),
    })
}

/// The body of a `[PREFIX…]` marker, if the line is one.
fn bracketed<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix)?.strip_suffix(']')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back_the_same() {
        use crate::engine::ReviewEvent;
        let events = [
            ReviewEvent::Batch { index: 1, total: 2, agent: "claude".into(), label: "Agente 1/2 (claude)".into() },
            ReviewEvent::Session { agent: "claude".into(), id: "s-1".into() },
            ReviewEvent::Error("sin red".into()),
            ReviewEvent::Document("# Informe\nuno".into()),
        ];
        let read: Vec<StreamLine> = events.iter().map(|event| parse_stream_line(&line_of(event))).collect();
        assert_eq!(read, [
            StreamLine::Batch { index: 1, total: 2, agent: "claude".into(), label: "Agente 1/2 (claude)".into() },
            StreamLine::Session { agent: "claude".into(), id: "s-1".into() },
            StreamLine::Error("sin red".into()),
            StreamLine::Document("# Informe\nuno".into()),
        ]);
        assert_eq!(parse_stream_line(&run_line("123")), StreamLine::Run("123".into()));
    }

    #[test]
    fn the_ipc_envelope_gives_the_stream_inside_and_says_where_it_ends() {
        let chunk = serde_json::json!({ "event": "review.output", "data": "a piece" }).to_string();
        let error = serde_json::json!({ "event": "review.output", "data": "[ERROR] boom" }).to_string();
        let done = serde_json::json!({ "event": "review.done" }).to_string();
        let ack = serde_json::json!({ "id": "1", "ok": true }).to_string();

        assert_eq!(parse_ipc_line(&chunk), IpcLine::Stream(StreamLine::Text("a piece".into())));
        assert_eq!(parse_ipc_line(&error), IpcLine::Stream(StreamLine::Error("boom".into())));
        assert_eq!(parse_ipc_line(&done), IpcLine::End);
        assert_eq!(parse_ipc_line(&ack), IpcLine::Other);
        assert_eq!(parse_ipc_line("not json"), IpcLine::Other);
        let refused = serde_json::json!({ "id": "1", "ok": false, "error": "cwd and question required" }).to_string();
        assert_eq!(parse_ipc_line(&refused), IpcLine::Refused("cwd and question required".into()));
    }

    #[test]
    fn a_batch_marker_carries_its_counts_agent_and_label() {
        assert_eq!(
            parse_stream_line("[BATCH:1/3:codex:Batch 1/3]"),
            StreamLine::Batch { index: 1, total: 3, agent: "codex".into(), label: "Batch 1/3".into() }
        );
    }

    #[test]
    fn a_label_with_colons_survives_intact() {
        // Only the counts are split off; the label is whatever follows.
        assert_eq!(
            parse_stream_line("[BATCH:1/2:claude:algo: con dos puntos]"),
            StreamLine::Batch { index: 1, total: 2, agent: "claude".into(), label: "algo: con dos puntos".into() }
        );
    }

    #[test]
    fn the_session_marker_splits_agent_from_id() {
        assert_eq!(
            parse_stream_line("[SESSION:codex:sess-9]"),
            StreamLine::Session { agent: "codex".into(), id: "sess-9".into() }
        );
    }

    #[test]
    fn synthesis_done_tools_and_errors_are_recognised() {
        assert_eq!(parse_stream_line("[SYNTHESIS]"), StreamLine::Synthesis);
        assert_eq!(parse_stream_line("[DONE]"), StreamLine::Done);
        assert_eq!(parse_stream_line("[TOOL] Read foo.rs"), StreamLine::Tool("Read foo.rs".into()));
        assert_eq!(parse_stream_line("[ERROR] se rompió"), StreamLine::Error("se rompió".into()));
    }

    #[test]
    fn report_text_is_left_alone() {
        assert_eq!(parse_stream_line("**Veredicto:** fail"), StreamLine::Text("**Veredicto:** fail".into()));
    }

    #[test]
    fn a_line_that_merely_looks_like_a_marker_stays_in_the_report() {
        // A finding can quote one. Swallowing it would drop it from the report.
        assert_eq!(
            parse_stream_line("[BATCH: esto no son cuentas]"),
            StreamLine::Text("[BATCH: esto no son cuentas]".into())
        );
    }

    #[test]
    fn the_document_marker_carries_the_whole_report() {
        assert_eq!(
            parse_stream_line("[DOCUMENT]\n## Revisión: feat/x\nBase: `main`"),
            StreamLine::Document("## Revisión: feat/x\nBase: `main`".into())
        );
    }

    #[test]
    fn a_report_that_merely_mentions_the_marker_is_still_report() {
        // Markers are recognised at the start of a chunk, and the document's
        // own body can quote anything.
        assert_eq!(
            parse_stream_line("mira el [DOCUMENT] ese"),
            StreamLine::Text("mira el [DOCUMENT] ese".into())
        );
    }

    #[test]
    fn a_line_travels_as_a_typed_event() {
        let batch = serde_json::to_value(parse_stream_line("[BATCH:1/2:claude:Agente 1/2 (claude)]")).expect("json");
        assert_eq!(batch, serde_json::json!({ "kind": "batch", "value": { "index": 1, "total": 2, "agent": "claude", "label": "Agente 1/2 (claude)" } }));
        let text = serde_json::to_value(parse_stream_line("## Informe")).expect("json");
        assert_eq!(text, serde_json::json!({ "kind": "text", "value": "## Informe" }));
        let done = serde_json::to_value(parse_stream_line("[DONE]")).expect("json");
        assert_eq!(done, serde_json::json!({ "kind": "done" }));
    }
}
