//! Boards: the agile boards an account has, their columns, and which column
//! each issue falls in.

use serde::Serialize;
use serde_json::Value;

use crate::issue::{text, Issue};

/// The three columns every board reads as, by Jira's status category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub enum BoardCategory {
    Todo,
    InProgress,
    Done,
}

/// The column a status category reads as; anything unknown is to-do.
pub fn board_category(status_category: &str) -> BoardCategory {
    match status_category {
        "indeterminate" => BoardCategory::InProgress,
        "done" => BoardCategory::Done,
        _ => BoardCategory::Todo,
    }
}

/// The three categories in board order.
pub const CATEGORIES: [BoardCategory; 3] = [BoardCategory::Todo, BoardCategory::InProgress, BoardCategory::Done];

/// An agile board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct AgileBoard {
    // Board ids are small; a JS number holds them, where a bigint would not
    // survive Tauri's JSON.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: u64,
    pub name: String,
}

/// A board column and the statuses it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct AgileColumn {
    pub name: String,
    pub status_ids: Vec<String>,
}

/// A column with the issues in it, in board order. A board's own column has
/// its name; on a board without columns the lane is a status category, which
/// each client names in its own language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct BoardLane {
    pub name: String,
    pub category: Option<BoardCategory>,
    pub issues: Vec<Issue>,
}

/// Someone with issues on the board, for its filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraAssignee"))]
pub struct Assignee {
    pub id: String,
    pub name: String,
    pub avatar: String,
}

/// The people with issues, each once, in the order they first appear.
pub fn assignees(issues: &[Issue]) -> Vec<Assignee> {
    let mut found: Vec<Assignee> = Vec::new();
    for issue in issues {
        let is_new = !issue.assignee_id.is_empty() && !found.iter().any(|a| a.id == issue.assignee_id);
        if is_new {
            found.push(Assignee { id: issue.assignee_id.clone(), name: issue.assignee.clone(), avatar: issue.assignee_avatar.clone() });
        }
    }
    found
}

/// The people with the user first, as they look for themselves the most.
pub fn me_first(mut people: Vec<Assignee>, me: Option<&str>) -> Vec<Assignee> {
    // A stable sort: the rest keep their order.
    people.sort_by_key(|person| Some(person.id.as_str()) != me);
    people
}

/// The board as it is drawn: the issues of `assignee` (all when empty) in
/// the board's columns, or in the three categories when it has none.
pub fn board_view(issues: &[Issue], columns: &[AgileColumn], assignee: &str) -> Vec<BoardLane> {
    let mut shown: Vec<Issue> = Vec::new();
    for issue in issues {
        let is_shown = assignee.is_empty() || issue.assignee_id == assignee;
        if !is_shown {
            continue;
        }
        shown.push(issue.clone());
    }
    if !columns.is_empty() {
        return lanes(&shown, columns);
    }
    category_lanes(&shown)
        .into_iter()
        .map(|(category, issues)| BoardLane { name: String::new(), category: Some(category), issues })
        .collect()
}

/// `/rest/agile/1.0/board`: the boards, those without an id left out.
pub fn parse_boards(json: &Value) -> Vec<AgileBoard> {
    let values = json.get("values").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut boards = Vec::new();
    for value in values {
        let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
        if id == 0 {
            continue;
        }
        boards.push(AgileBoard { id, name: text(value, "/name") });
    }
    boards
}

/// `/rest/agile/1.0/board/{id}/configuration`: the columns and their
/// statuses, those without a name left out.
pub fn parse_columns(json: &Value) -> Vec<AgileColumn> {
    let columns = json.pointer("/columnConfig/columns").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut parsed = Vec::new();
    for column in columns {
        let name = text(column, "/name");
        if name.is_empty() {
            continue;
        }
        let statuses = column.get("statuses").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        parsed.push(AgileColumn { name, status_ids: statuses.iter().map(|s| text(s, "/id")).collect() });
    }
    parsed
}

/// The issues laid out in the board's columns by status. An issue whose
/// status no column holds goes to the first one, so it is not lost.
pub fn lanes(issues: &[Issue], columns: &[AgileColumn]) -> Vec<BoardLane> {
    let mut lanes: Vec<BoardLane> = columns.iter().map(|c| BoardLane { name: c.name.clone(), category: None, issues: Vec::new() }).collect();
    for issue in issues {
        let holding = columns.iter().position(|c| c.status_ids.contains(&issue.status_id));
        if let Some(lane) = lanes.get_mut(holding.unwrap_or(0)) {
            lane.issues.push(issue.clone());
        }
    }
    lanes
}

/// The issues laid out in the three category columns, for a list with no
/// board of its own.
pub fn category_lanes(issues: &[Issue]) -> Vec<(BoardCategory, Vec<Issue>)> {
    let mut lanes = Vec::new();
    for category in CATEGORIES {
        let mut of_category = Vec::new();
        for issue in issues {
            if board_category(&issue.status_category) != category {
                continue;
            }
            of_category.push(issue.clone());
        }
        lanes.push((category, of_category));
    }
    lanes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn issue(key: &str, status_id: &str, category: &str) -> Issue {
        Issue { key: key.into(), status_id: status_id.into(), status_category: category.into(), ..Issue::default() }
    }

    fn keys(issues: &[Issue]) -> Vec<&str> {
        issues.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn status_categories_read_as_board_columns() {
        assert_eq!(board_category("new"), BoardCategory::Todo);
        assert_eq!(board_category("indeterminate"), BoardCategory::InProgress);
        assert_eq!(board_category("done"), BoardCategory::Done);
        assert_eq!(board_category(""), BoardCategory::Todo);
        assert_eq!(board_category("undefined"), BoardCategory::Todo);
    }

    #[test]
    fn issues_spread_across_the_three_categories() {
        let issues = [issue("A-1", "", "new"), issue("A-2", "", "indeterminate"), issue("A-3", "", "done"), issue("A-4", "", "new")];
        let lanes = category_lanes(&issues);
        let read: Vec<_> = lanes.iter().map(|(c, l)| (*c, keys(l))).collect();
        assert_eq!(read, [
            (BoardCategory::Todo, vec!["A-1", "A-4"]),
            (BoardCategory::InProgress, vec!["A-2"]),
            (BoardCategory::Done, vec!["A-3"]),
        ]);
        assert!(category_lanes(&[]).iter().all(|(_, l)| l.is_empty()));
    }

    #[test]
    fn boards_have_an_id_and_a_name() {
        let json = json!({ "values": [{ "id": 22, "name": "My Board" }, { "id": 5, "name": "Sprint" }, { "name": "no id" }] });
        assert_eq!(parse_boards(&json), [AgileBoard { id: 22, name: "My Board".into() }, AgileBoard { id: 5, name: "Sprint".into() }]);
        assert!(parse_boards(&json!({})).is_empty());
        assert!(parse_boards(&Value::Null).is_empty());
    }

    #[test]
    fn columns_hold_their_status_ids() {
        let json = json!({ "columnConfig": { "columns": [
            { "name": "To Do", "statuses": [{ "id": "10000" }, { "id": "10001" }] },
            { "name": "In Progress", "statuses": [{ "id": 10002 }] },
            { "name": "", "statuses": [] }
        ]}});
        assert_eq!(parse_columns(&json), [
            AgileColumn { name: "To Do".into(), status_ids: vec!["10000".into(), "10001".into()] },
            AgileColumn { name: "In Progress".into(), status_ids: vec!["10002".into()] },
        ]);
        assert!(parse_columns(&json!({})).is_empty());
    }

    #[test]
    fn issues_fall_in_the_column_of_their_status() {
        let columns = [
            AgileColumn { name: "To Do".into(), status_ids: vec!["10000".into()] },
            AgileColumn { name: "In Progress".into(), status_ids: vec!["10002".into()] },
            AgileColumn { name: "Done".into(), status_ids: vec!["10003".into()] },
        ];
        let issues = [issue("A-1", "10000", ""), issue("A-2", "10002", ""), issue("A-3", "10003", ""), issue("A-4", "99999", "")];
        let read: Vec<_> = lanes(&issues, &columns).into_iter().map(|l| (l.name.clone(), keys(&l.issues).join(","))).collect();
        assert_eq!(read, [
            ("To Do".to_string(), "A-1,A-4".to_string()),
            ("In Progress".to_string(), "A-2".to_string()),
            ("Done".to_string(), "A-3".to_string()),
        ]);
    }

    fn assigned(key: &str, id: &str, name: &str) -> Issue {
        Issue { key: key.into(), assignee_id: id.into(), assignee: name.into(), ..Issue::default() }
    }

    #[test]
    fn each_assignee_once_in_order_and_nobody_for_unassigned() {
        let issues = [assigned("A-1", "u2", "Bea"), assigned("A-2", "", ""), assigned("A-3", "u1", "Ana"), assigned("A-4", "u2", "Bea")];
        let read: Vec<_> = assignees(&issues).into_iter().map(|a| (a.id, a.name)).collect();
        assert_eq!(read, [("u2".to_string(), "Bea".to_string()), ("u1".to_string(), "Ana".to_string())]);
    }

    #[test]
    fn the_board_view_filters_by_assignee_and_uses_the_boards_columns() {
        let columns = [AgileColumn { name: "To Do".into(), status_ids: vec!["1".into()] }];
        let issues = [assigned("A-1", "u1", "Ana"), assigned("A-2", "u2", "Bea")];
        let lanes = board_view(&issues, &columns, "u2");
        assert_eq!(lanes.len(), 1);
        assert_eq!((lanes[0].name.as_str(), lanes[0].category), ("To Do", None));
        assert_eq!(keys(&lanes[0].issues), ["A-2"]);
        assert_eq!(board_view(&issues, &columns, "")[0].issues.len(), 2, "no filter is everyone");
    }

    #[test]
    fn without_columns_the_board_is_the_three_categories() {
        let issues = [issue("A-1", "", "done")];
        let lanes = board_view(&issues, &[], "");
        let read: Vec<_> = lanes.iter().map(|l| (l.category, l.issues.len())).collect();
        assert_eq!(read, [(Some(BoardCategory::Todo), 0), (Some(BoardCategory::InProgress), 0), (Some(BoardCategory::Done), 1)]);
    }

    #[test]
    fn the_user_goes_first_and_the_rest_stay_as_they_were() {
        let person = |id: &str| Assignee { id: id.into(), name: id.into(), avatar: String::new() };
        let ids = |people: Vec<Assignee>| people.into_iter().map(|one| one.id).collect::<Vec<_>>();
        let people = || vec![person("ana"), person("me"), person("leo")];
        assert_eq!(ids(me_first(people(), Some("me"))), ["me", "ana", "leo"]);
        assert_eq!(ids(me_first(people(), Some("nobody"))), ["ana", "me", "leo"]);
        assert_eq!(ids(me_first(people(), None)), ["ana", "me", "leo"]);
    }
}
