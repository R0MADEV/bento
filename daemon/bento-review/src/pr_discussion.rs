//! A pull request's conversation as every client shows it: what was said on
//! it and the reviews sent, oldest first. Which of GitHub's entries count is
//! decided here once — the desktop, the CLI and the phone page used to pick
//! their own and showed different threads for the same PR.

use serde::Serialize;
use serde_json::Value;

/// One thing said on the PR. `decision` is a review's verdict as GitHub
/// names it (`APPROVED`, `CHANGES_REQUESTED`, `DISMISSED`); a plain comment,
/// or a review that only comments, has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct DiscussionEntry {
    pub author: String,
    pub body: String,
    /// When it was said (ISO 8601), empty when GitHub does not say.
    pub time: String,
    pub decision: Option<String>,
}

/// The conversation of PR `pr` in the repo at `cwd`.
pub fn conversation(cwd: &str, pr: u64) -> Result<Vec<DiscussionEntry>, String> {
    Ok(entries_of(&crate::pr::discussion(cwd, pr)?))
}

/// `{ comments, reviews }` as GitHub's REST API gives them, as the thread
/// shows it: a review still being written is nobody's yet, a review counts
/// when it says something or gives a verdict, a comment when it says
/// something; then oldest first.
pub fn entries_of(raw: &Value) -> Vec<DiscussionEntry> {
    let mut entries = Vec::new();
    for review in listed(raw, "reviews") {
        let Some(entry) = review_entry(review) else { continue };
        entries.push(entry);
    }
    for comment in listed(raw, "comments") {
        let body = text(comment, "body");
        if body.trim().is_empty() {
            continue;
        }
        entries.push(DiscussionEntry { author: author(comment), body, time: text(comment, "created_at"), decision: None });
    }
    // Stable: what GitHub gave at the same second keeps its order.
    entries.sort_by(|a, b| a.time.cmp(&b.time));
    entries
}

fn review_entry(review: &Value) -> Option<DiscussionEntry> {
    let state = text(review, "state");
    if state == "PENDING" {
        return None;
    }
    let body = text(review, "body");
    let decision = (!state.is_empty() && state != "COMMENTED").then_some(state);
    let says_something = !body.trim().is_empty();
    if !says_something && decision.is_none() {
        return None;
    }
    Some(DiscussionEntry { author: author(review), body, time: text(review, "submitted_at"), decision })
}

fn listed<'a>(raw: &'a Value, key: &str) -> &'a [Value] {
    raw.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn text(entry: &Value, key: &str) -> String {
    entry.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn author(entry: &Value) -> String {
    crate::pr::author_login(entry).unwrap_or("?").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(entries: &[DiscussionEntry]) -> Vec<(&str, &str, Option<&str>)> {
        let mut read = Vec::new();
        for entry in entries {
            read.push((entry.author.as_str(), entry.body.as_str(), entry.decision.as_deref()));
        }
        read
    }

    #[test]
    fn comments_and_reviews_come_together_oldest_first() {
        let raw = json!({
            "comments": [{ "user": { "login": "ana" }, "body": "second", "created_at": "2026-01-02T00:00:00Z" }],
            "reviews": [
                { "user": { "login": "bea" }, "body": "third", "state": "COMMENTED", "submitted_at": "2026-01-03T00:00:00Z" },
                { "user": { "login": "eva" }, "body": "first", "state": "CHANGES_REQUESTED", "submitted_at": "2026-01-01T00:00:00Z" },
            ],
        });
        assert_eq!(said(&entries_of(&raw)), [("eva", "first", Some("CHANGES_REQUESTED")), ("ana", "second", None), ("bea", "third", None)]);
    }

    #[test]
    fn a_review_still_being_written_is_not_shown() {
        let raw = json!({ "reviews": [{ "user": { "login": "yo" }, "body": "draft", "state": "PENDING", "submitted_at": "" }] });
        assert!(entries_of(&raw).is_empty());
    }

    #[test]
    fn a_verdict_without_words_is_still_said_but_an_empty_comment_is_not() {
        let raw = json!({
            "reviews": [
                { "user": { "login": "eva" }, "body": "", "state": "APPROVED", "submitted_at": "2026-01-01T00:00:00Z" },
                { "user": { "login": "bea" }, "body": "  ", "state": "COMMENTED", "submitted_at": "2026-01-02T00:00:00Z" },
            ],
            "comments": [{ "user": { "login": "ana" }, "body": "", "created_at": "2026-01-03T00:00:00Z" }],
        });
        assert_eq!(said(&entries_of(&raw)), [("eva", "", Some("APPROVED"))]);
    }

    #[test]
    fn what_github_does_not_say_reads_as_nothing() {
        assert!(entries_of(&Value::Null).is_empty());
        let raw = json!({ "comments": [{ "body": "hola" }] });
        assert_eq!(entries_of(&raw), [DiscussionEntry { author: "?".into(), body: "hola".into(), time: String::new(), decision: None }]);
    }
}
