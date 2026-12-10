//! An issue opened: its description, people, metadata, attachments, linked
//! pull requests and comments.

use serde::Serialize;
use serde_json::Value;

use crate::issue::text;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraAttachment"))]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub content: String,
    pub thumbnail: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraPullRequest"))]
pub struct PullRequest {
    pub title: String,
    pub url: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraComment"))]
pub struct Comment {
    pub author: String,
    /// ISO timestamp, as Jira sends it.
    pub created: String,
    /// Wiki markup.
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct IssueDetail {
    /// Jira's own HTML when it rendered one, else the wiki markup.
    pub description: String,
    pub is_rendered_html: bool,
    /// The wiki markup as written: what a terminal shows and an editor edits.
    pub raw_description: String,
    pub attachments: Vec<Attachment>,
    pub pull_requests: Vec<PullRequest>,
    pub assignee: String,
    pub assignee_avatar: String,
    pub reporter: String,
    pub reporter_avatar: String,
    pub priority: String,
    pub sprint: String,
    pub fix_versions: Vec<String>,
    pub estimate: String,
    /// Its epic or parent, sub-tasks, links and, for an epic, its issues.
    pub relations: crate::relations::Relations,
}

const SECONDS_PER_HOUR: f64 = 3600.0;

fn list<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    value.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// The names in a list of `{name}` objects, the unnamed ones dropped.
fn names(value: &Value, pointer: &str) -> Vec<String> {
    let mut named = Vec::new();
    for item in list(value, pointer) {
        let name = text(item, "/name");
        if name.is_empty() {
            continue;
        }
        named.push(name);
    }
    named
}

/// `api/2/issue/{key}?expand=renderedFields`: every absent value defaulted.
/// The linked pull requests come from another call (`parse_pull_requests`).
pub fn parse_issue_detail(json: &Value) -> IssueDetail {
    let raw_description = text(json, "/fields/description");
    let rendered = text(json, "/renderedFields/description");
    let is_rendered_html = !rendered.is_empty();
    let seconds = json.pointer("/fields/timeoriginalestimate").and_then(Value::as_f64).unwrap_or(0.0);
    let attachments = list(json, "/fields/attachment")
        .iter()
        .map(|a| Attachment {
            id: text(a, "/id"),
            filename: text(a, "/filename"),
            content: text(a, "/content"),
            thumbnail: text(a, "/thumbnail"),
            mime_type: text(a, "/mimeType"),
        })
        .collect();
    IssueDetail {
        description: if is_rendered_html { rendered } else { raw_description.clone() },
        is_rendered_html,
        raw_description,
        attachments,
        pull_requests: Vec::new(),
        assignee: text(json, "/fields/assignee/displayName"),
        assignee_avatar: text(json, "/fields/assignee/avatarUrls/48x48"),
        reporter: text(json, "/fields/reporter/displayName"),
        reporter_avatar: text(json, "/fields/reporter/avatarUrls/48x48"),
        priority: text(json, "/fields/priority/name"),
        // Sprints live in a per-instance custom field; 10020 is the common default.
        sprint: names(json, "/fields/customfield_10020").join(", "),
        fix_versions: names(json, "/fields/fixVersions"),
        estimate: estimate_of(seconds),
        relations: crate::relations::parse_relations(json),
    }
}

/// Seconds as whole hours ("2h"); nothing when there is no estimate.
fn estimate_of(seconds: f64) -> String {
    if seconds <= 0.0 {
        return String::new();
    }
    format!("{}h", (seconds / SECONDS_PER_HOUR).round())
}

/// The linked pull requests, which only instances with the dev-info panel
/// report.
pub fn parse_pull_requests(json: &Value) -> Vec<PullRequest> {
    let mut pull_requests = Vec::new();
    for detail in list(json, "/detail") {
        for pr in list(detail, "/pullRequests") {
            pull_requests.push(PullRequest { title: text(pr, "/title"), url: text(pr, "/url"), status: text(pr, "/status") });
        }
    }
    pull_requests
}

/// `api/2/issue/{key}/comment`: the comments as Jira orders them.
pub fn parse_comments(json: &Value) -> Vec<Comment> {
    list(json, "/comments")
        .iter()
        .map(|c| Comment { author: text(c, "/author/displayName"), created: text(c, "/created"), body: text(c, "/body") })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw(fields: Value) -> Value {
        json!({ "fields": fields })
    }

    #[test]
    fn an_issue_with_nothing_set_has_safe_empty_values() {
        assert_eq!(parse_issue_detail(&raw(json!({}))), IssueDetail::default());
        assert_eq!(parse_issue_detail(&Value::Null), IssueDetail::default());
    }

    #[test]
    fn the_rendered_html_wins_and_says_so_keeping_the_markup() {
        let detail = parse_issue_detail(&json!({ "fields": { "description": "raw text" }, "renderedFields": { "description": "<p>html</p>" } }));
        assert_eq!((detail.description.as_str(), detail.is_rendered_html), ("<p>html</p>", true));
        assert_eq!(detail.raw_description, "raw text");
    }

    #[test]
    fn without_rendered_html_it_is_the_wiki_markup() {
        let detail = parse_issue_detail(&raw(json!({ "description": "h1. Title" })));
        assert_eq!((detail.description.as_str(), detail.is_rendered_html), ("h1. Title", false));
        let empty_render = parse_issue_detail(&json!({ "fields": { "description": "raw" }, "renderedFields": { "description": "" } }));
        assert_eq!((empty_render.description.as_str(), empty_render.is_rendered_html), ("raw", false));
    }

    #[test]
    fn attachments_keep_their_fields_or_empty_ones() {
        let detail = parse_issue_detail(&raw(json!({ "attachment": [
            { "id": "1", "filename": "a.png", "content": "/c", "thumbnail": "/t", "mimeType": "image/png" },
            {}
        ]})));
        let full = Attachment { id: "1".into(), filename: "a.png".into(), content: "/c".into(), thumbnail: "/t".into(), mime_type: "image/png".into() };
        assert_eq!(detail.attachments, [full, Attachment::default()]);
    }

    #[test]
    fn people_and_metadata() {
        let detail = parse_issue_detail(&raw(json!({
            "assignee": { "displayName": "Ana", "avatarUrls": { "48x48": "/ana.png" } },
            "reporter": { "displayName": "Bea", "avatarUrls": { "48x48": "/bea.png" } },
            "priority": { "name": "High" },
            "customfield_10020": [{ "name": "S1" }, {}, { "name": "S2" }],
            "fixVersions": [{ "name": "1.0" }, {}]
        })));
        assert_eq!((detail.assignee.as_str(), detail.assignee_avatar.as_str()), ("Ana", "/ana.png"));
        assert_eq!((detail.reporter.as_str(), detail.reporter_avatar.as_str()), ("Bea", "/bea.png"));
        assert_eq!(detail.priority, "High");
        assert_eq!(detail.sprint, "S1, S2");
        assert_eq!(detail.fix_versions, ["1.0"]);
    }

    #[test]
    fn the_estimate_is_in_whole_hours() {
        let estimate = |seconds: Value| parse_issue_detail(&raw(json!({ "timeoriginalestimate": seconds }))).estimate;
        assert_eq!(estimate(json!(7200)), "2h");
        assert_eq!(estimate(json!(5400)), "2h");
        assert_eq!(estimate(json!(5000)), "1h");
        assert_eq!(estimate(json!(0)), "");
        assert_eq!(estimate(Value::Null), "");
    }

    #[test]
    fn pull_requests_flatten_across_entries() {
        let prs = parse_pull_requests(&json!({ "detail": [
            { "pullRequests": [{ "title": "One", "url": "/1", "status": "OPEN" }] },
            { "pullRequests": [{}] },
            {}
        ]}));
        assert_eq!(prs, [PullRequest { title: "One".into(), url: "/1".into(), status: "OPEN".into() }, PullRequest::default()]);
        assert!(parse_pull_requests(&Value::Null).is_empty());
    }

    #[test]
    fn comments_have_their_author_date_and_body() {
        let comments = parse_comments(&json!({ "comments": [
            { "body": "hola", "author": { "displayName": "Ana" }, "created": "2026-01-02T10:00:00.000+0100" },
            { "body": "x" }
        ]}));
        assert_eq!(comments, [
            Comment { author: "Ana".into(), created: "2026-01-02T10:00:00.000+0100".into(), body: "hola".into() },
            Comment { body: "x".into(), ..Comment::default() },
        ]);
        assert!(parse_comments(&json!({})).is_empty());
    }
}
