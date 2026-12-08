//! The phone's review stream as server-sent events. Each line of the review
//! stream goes out already typed (`bento_review::stream::StreamLine`), so the
//! page paints events instead of parsing the `[MARKERS]` with its own copy of
//! the format.

/// One SSE frame for one line of the review stream.
pub(super) fn review_frame(line: &str) -> String {
    let event = bento_review::stream::parse_stream_line(line);
    // JSON escapes the newlines, so a multi-line report stays one frame.
    let encoded = serde_json::to_string(&event).unwrap_or_else(|_| "{\"kind\":\"text\",\"value\":\"\"}".to_string());
    format!("data: {encoded}\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event_of(frame: &str) -> serde_json::Value {
        let body = frame.strip_prefix("data: ").and_then(|f| f.strip_suffix("\n\n")).expect("an SSE frame");
        serde_json::from_str(body).expect("json")
    }

    #[test]
    fn a_marker_goes_out_typed() {
        let event = event_of(&review_frame("[RUN:run-1]"));
        assert_eq!(event, serde_json::json!({ "kind": "run", "value": "run-1" }));
    }

    #[test]
    fn report_text_goes_out_as_text_even_with_newlines() {
        let event = event_of(&review_frame("## Informe\nuno"));
        assert_eq!(event, serde_json::json!({ "kind": "text", "value": "## Informe\nuno" }));
    }

    #[test]
    fn the_document_carries_the_whole_report() {
        let event = event_of(&review_frame("[DOCUMENT]\n# Informe"));
        assert_eq!(event, serde_json::json!({ "kind": "document", "value": "# Informe" }));
    }
}
