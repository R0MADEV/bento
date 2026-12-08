//! What an issue hangs from and what hangs from it: its epic or parent, its
//! sub-tasks, the issues linked to it (blocks, relates to…), and, for an
//! epic, the issues in it.

use serde::Serialize;
use serde_json::Value;

use crate::issue::text;

/// Another issue, as a relation shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct LinkedIssue {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub status_category: String,
    #[serde(rename = "type")]
    #[cfg_attr(feature = "ts", ts(rename = "type"))]
    pub kind: String,
}

/// A link to another issue, worded from this issue's side ("blocks",
/// "is blocked by").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct IssueLink {
    pub relation: String,
    pub issue: LinkedIssue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct Relations {
    /// Its epic, or the issue it is a sub-task of.
    pub parent: Option<LinkedIssue>,
    pub subtasks: Vec<LinkedIssue>,
    pub links: Vec<IssueLink>,
    /// An epic's issues; read apart (`children`), empty for any other issue.
    pub children: Vec<LinkedIssue>,
    /// It is an epic, or above: it has issues of its own.
    pub is_epic: bool,
}

/// An issue as Jira nests it in a relation (`{key, fields: {…}}`).
pub fn linked_issue(raw: &Value) -> LinkedIssue {
    LinkedIssue {
        key: text(raw, "/key"),
        summary: text(raw, "/fields/summary"),
        status: text(raw, "/fields/status/name"),
        status_category: text(raw, "/fields/status/statusCategory/key"),
        kind: text(raw, "/fields/issuetype/name"),
    }
}

fn list<'a>(json: &'a Value, pointer: &str) -> &'a [Value] {
    json.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// One of `issuelinks`: the other issue, and the link worded from this side.
/// The other issue is `outwardIssue` when this one points at it.
fn link_of(raw: &Value) -> Option<IssueLink> {
    if let Some(other) = raw.get("outwardIssue") {
        return Some(IssueLink { relation: text(raw, "/type/outward"), issue: linked_issue(other) });
    }
    let other = raw.get("inwardIssue")?;
    Some(IssueLink { relation: text(raw, "/type/inward"), issue: linked_issue(other) })
}

/// The relations in an issue's fields (`parent`, `subtasks`, `issuelinks`,
/// `issuetype.hierarchyLevel`).
pub fn parse_relations(json: &Value) -> Relations {
    let level = json.pointer("/fields/issuetype/hierarchyLevel").and_then(Value::as_i64).unwrap_or(0);
    Relations {
        parent: json.pointer("/fields/parent").map(linked_issue),
        subtasks: list(json, "/fields/subtasks").iter().map(linked_issue).collect(),
        links: list(json, "/fields/issuelinks").iter().filter_map(link_of).collect(),
        children: Vec::new(),
        is_epic: level >= 1,
    }
}

/// A search's issues as relations: an epic's children.
pub fn parse_children(json: &Value) -> Vec<LinkedIssue> {
    list(json, "/issues").iter().map(linked_issue).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn nested(key: &str, summary: &str, status: &str, category: &str, kind: &str) -> Value {
        json!({ "key": key, "fields": { "summary": summary, "status": { "name": status, "statusCategory": { "key": category } }, "issuetype": { "name": kind } } })
    }

    fn linked(key: &str, summary: &str, status: &str, category: &str, kind: &str) -> LinkedIssue {
        LinkedIssue { key: key.into(), summary: summary.into(), status: status.into(), status_category: category.into(), kind: kind.into() }
    }

    #[test]
    fn the_parent_subtasks_and_links_are_read_from_its_fields() {
        let json = json!({ "fields": {
            "issuetype": { "name": "Tarea", "hierarchyLevel": 0 },
            "parent": nested("APP-1", "App móvil", "En curso", "indeterminate", "Epic"),
            "subtasks": [nested("APP-9", "Test", "Por hacer", "new", "Subtarea")],
            "issuelinks": [
                { "type": { "inward": "is blocked by", "outward": "blocks" }, "outwardIssue": nested("APP-3", "Login", "Hecho", "done", "Tarea") },
                { "type": { "inward": "is blocked by", "outward": "blocks" }, "inwardIssue": nested("APP-4", "API", "Por hacer", "new", "Tarea") }
            ]
        }});
        let relations = parse_relations(&json);
        assert_eq!(relations.parent, Some(linked("APP-1", "App móvil", "En curso", "indeterminate", "Epic")));
        assert_eq!(relations.subtasks, [linked("APP-9", "Test", "Por hacer", "new", "Subtarea")]);
        assert_eq!(relations.links, [
            IssueLink { relation: "blocks".into(), issue: linked("APP-3", "Login", "Hecho", "done", "Tarea") },
            IssueLink { relation: "is blocked by".into(), issue: linked("APP-4", "API", "Por hacer", "new", "Tarea") },
        ]);
        assert!(!relations.is_epic);
    }

    #[test]
    fn an_epic_is_known_by_its_level_and_an_issue_without_relations_has_none() {
        assert!(parse_relations(&json!({ "fields": { "issuetype": { "name": "Épica", "hierarchyLevel": 1 } } })).is_epic);
        assert_eq!(parse_relations(&json!({ "fields": {} })), Relations::default());
        assert_eq!(parse_relations(&Value::Null), Relations::default());
    }

    #[test]
    fn an_epics_children_come_from_a_search() {
        let json = json!({ "issues": [nested("APP-2", "Pantalla", "Hecho", "done", "Historia")] });
        assert_eq!(parse_children(&json), [linked("APP-2", "Pantalla", "Hecho", "done", "Historia")]);
        assert!(parse_children(&json!({})).is_empty());
    }
}
