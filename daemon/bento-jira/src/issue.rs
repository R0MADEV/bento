//! An issue as lists and boards show it, and the issue a task's branch names.

use serde::Serialize;
use serde_json::Value;

/// An issue flattened from Jira's `issues[].fields.*`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraIssue"))]
#[serde(rename_all = "camelCase", default)]
pub struct Issue {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub status_id: String,
    pub status_category: String,
    #[serde(rename = "type")]
    #[cfg_attr(feature = "ts", ts(rename = "type"))]
    pub kind: String,
    pub assignee: String,
    pub assignee_id: String,
    pub assignee_avatar: String,
}

/// A string at `pointer` in `value`, or empty.
pub(crate) fn text(value: &Value, pointer: &str) -> String {
    match value.pointer(pointer) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// One issue of a search or board answer.
pub fn issue_of(raw: &Value) -> Issue {
    Issue {
        key: text(raw, "/key"),
        summary: text(raw, "/fields/summary"),
        status: text(raw, "/fields/status/name"),
        status_id: text(raw, "/fields/status/id"),
        status_category: text(raw, "/fields/status/statusCategory/key"),
        kind: text(raw, "/fields/issuetype/name"),
        assignee: text(raw, "/fields/assignee/displayName"),
        assignee_id: text(raw, "/fields/assignee/accountId"),
        assignee_avatar: text(raw, "/fields/assignee/avatarUrls/48x48"),
    }
}

/// The issues of a search or board answer; none when it has no list.
pub fn parse_issues(json: &Value) -> Vec<Issue> {
    let issues = json.get("issues").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    issues.iter().map(issue_of).collect()
}

/// The issue key a branch names ("feat/BEN-12-x" → "BEN-12"), if any.
pub fn issue_key_of(branch: &str) -> Option<String> {
    let bytes = branch.as_bytes();
    (0..bytes.len()).find_map(|start| key_at(bytes, start))
}

/// The key that starts at `start`, the longest one: an upper-case letter,
/// more upper-case letters or digits, a dash and digits.
fn key_at(bytes: &[u8], start: usize) -> Option<String> {
    if !bytes[start].is_ascii_uppercase() {
        return None;
    }
    let project_end = start + 1 + bytes[start + 1..].iter().take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit()).count();
    let has_project = project_end > start + 1;
    let has_dash = bytes.get(project_end) == Some(&b'-');
    if !(has_project && has_dash) {
        return None;
    }
    let digits = bytes[project_end + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes[start..project_end + 1 + digits]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_search_answer_becomes_flat_issues() {
        let sample = json!({ "issues": [{
            "key": "BEN-1",
            "fields": {
                "summary": "Add Docker panel",
                "status": { "id": "3", "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
                "issuetype": { "name": "Task" },
                "assignee": { "displayName": "Roman", "accountId": "u-1", "avatarUrls": { "48x48": "a.png" } }
            }
        }]});
        let expected = Issue {
            key: "BEN-1".into(),
            summary: "Add Docker panel".into(),
            status: "In Progress".into(),
            status_id: "3".into(),
            status_category: "indeterminate".into(),
            kind: "Task".into(),
            assignee: "Roman".into(),
            assignee_id: "u-1".into(),
            assignee_avatar: "a.png".into(),
        };
        assert_eq!(parse_issues(&sample), vec![expected]);
    }

    #[test]
    fn missing_fields_are_empty_and_a_missing_list_is_none() {
        let only_key = Issue { key: "X-1".into(), ..Issue::default() };
        assert_eq!(parse_issues(&json!({ "issues": [{ "key": "X-1", "fields": {} }] })), vec![only_key]);
        assert!(parse_issues(&json!({})).is_empty());
        assert!(parse_issues(&Value::Null).is_empty());
    }

    #[test]
    fn a_numeric_status_id_reads_as_text() {
        let raw = json!({ "key": "X-1", "fields": { "status": { "id": 10002 } } });
        assert_eq!(issue_of(&raw).status_id, "10002");
    }

    #[test]
    fn the_branch_names_its_issue() {
        assert_eq!(issue_key_of("feat/BEN-12-add-panel").as_deref(), Some("BEN-12"));
        assert_eq!(issue_key_of("DEITU-1636").as_deref(), Some("DEITU-1636"));
        assert_eq!(issue_key_of("A2B-7").as_deref(), Some("A2B-7"));
        assert_eq!(issue_key_of("feat/no-issue"), None);
        assert_eq!(issue_key_of("ben-12"), None, "keys are upper case");
    }
}
