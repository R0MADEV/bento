//! Moving an issue: the transitions Jira offers and the one that takes it to
//! a board column.

use serde::Serialize;
use serde_json::Value;

use crate::board::{board_category, AgileColumn, BoardCategory};
use crate::issue::text;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraTransition"))]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub id: String,
    pub name: String,
    /// The status it leads to.
    pub to_id: String,
    pub to_name: String,
    pub to_category: String,
}

/// `api/2/issue/{key}/transitions`, those without an id left out.
pub fn parse_transitions(json: &Value) -> Vec<Transition> {
    let transitions = json.get("transitions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut parsed = Vec::new();
    for t in transitions {
        let id = text(t, "/id");
        if id.is_empty() {
            continue;
        }
        parsed.push(Transition {
            id,
            name: text(t, "/name"),
            to_id: text(t, "/to/id"),
            to_name: text(t, "/to/name"),
            to_category: text(t, "/to/statusCategory/key"),
        });
    }
    parsed
}

/// The transitions worth offering on an issue: those that lead somewhere
/// other than the status it is in.
pub fn offered(transitions: &[Transition], current_status: &str) -> Vec<Transition> {
    let mut kept = Vec::new();
    for transition in transitions {
        if transition.to_name == current_status {
            continue;
        }
        kept.push(transition.clone());
    }
    kept
}

/// The transition that moves an issue into a board column, tried three ways:
/// by the column's name, by the statuses the column holds, and finally by the
/// category the column looks like (a column with statuses reads as
/// in-progress, an empty or unknown one as to-do).
pub fn for_column<'a>(transitions: &'a [Transition], column: &str, columns: &[AgileColumn]) -> Option<&'a Transition> {
    let by_name = transitions.iter().find(|t| t.to_name == column || t.name == column);
    if by_name.is_some() {
        return by_name;
    }
    let target = columns.iter().find(|c| c.name == column);
    let by_status = target.and_then(|c| transitions.iter().find(|t| c.status_ids.contains(&t.to_id)));
    if by_status.is_some() {
        return by_status;
    }
    let holds_statuses = target.is_some_and(|c| !c.status_ids.is_empty());
    let wanted = if holds_statuses { BoardCategory::InProgress } else { BoardCategory::Todo };
    for_category(transitions, wanted)
}

/// The transition into a status category: how a card moves on a board that
/// has no columns of its own.
pub fn for_category(transitions: &[Transition], category: BoardCategory) -> Option<&Transition> {
    transitions.iter().find(|t| board_category(&t.to_category) == category)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn transition(id: &str, to_name: &str, to_id: &str, category: &str) -> Transition {
        Transition { id: id.into(), name: to_name.into(), to_id: to_id.into(), to_name: to_name.into(), to_category: category.into() }
    }

    fn column(name: &str, status_ids: &[&str]) -> AgileColumn {
        AgileColumn { name: name.into(), status_ids: status_ids.iter().map(|s| s.to_string()).collect() }
    }

    fn id_of(found: Option<&Transition>) -> Option<&str> {
        found.map(|t| t.id.as_str())
    }

    #[test]
    fn jira_answers_become_transitions() {
        let json = json!({ "transitions": [
            { "id": "11", "name": "Start", "to": { "id": "3", "name": "Doing", "statusCategory": { "key": "indeterminate" } } },
            { "name": "no id" }
        ]});
        let expected = Transition { id: "11".into(), name: "Start".into(), to_id: "3".into(), to_name: "Doing".into(), to_category: "indeterminate".into() };
        assert_eq!(parse_transitions(&json), [expected]);
        assert!(parse_transitions(&Value::Null).is_empty());
    }

    #[test]
    fn the_status_it_is_in_is_not_offered() {
        let all = [transition("1", "To Do", "1", "new"), transition("2", "Doing", "2", "indeterminate")];
        assert_eq!(offered(&all, "To Do"), [all[1].clone()]);
    }

    #[test]
    fn by_the_target_status_or_the_transition_name() {
        assert_eq!(id_of(for_column(&[transition("1", "In Progress", "3", "new")], "In Progress", &[])), Some("1"));
        let renamed = Transition { name: "Start work".into(), ..transition("2", "Doing", "3", "indeterminate") };
        assert_eq!(id_of(for_column(&[renamed], "Start work", &[])), Some("2"));
    }

    #[test]
    fn by_the_statuses_the_target_column_holds() {
        let transitions = [transition("7", "Doing", "10021", "indeterminate")];
        assert_eq!(id_of(for_column(&transitions, "In Progress", &[column("In Progress", &["10021"])])), Some("7"));
        let other_column = [column("Done", &["10021"]), column("In Progress", &[])];
        assert_eq!(id_of(for_column(&transitions, "In Progress", &other_column)), None);
    }

    #[test]
    fn by_the_category_the_column_looks_like() {
        let in_progress = [transition("9", "Whatever", "5", "indeterminate")];
        assert_eq!(id_of(for_column(&in_progress, "Custom", &[column("Custom", &["999"])])), Some("9"));
        let to_do = [transition("9", "Whatever", "5", "new")];
        assert_eq!(id_of(for_column(&to_do, "Custom", &[column("Custom", &[])])), Some("9"));
        assert_eq!(id_of(for_column(&to_do, "Nowhere", &[])), Some("9"));
        let done = [transition("9", "Whatever", "5", "done")];
        assert_eq!(id_of(for_column(&done, "Custom", &[column("Custom", &[])])), None);
    }

    #[test]
    fn a_name_match_beats_the_category_and_nothing_finds_nothing() {
        let transitions = [transition("fallback", "Other", "1", "new"), transition("byName", "Target", "2", "done")];
        assert_eq!(id_of(for_column(&transitions, "Target", &[])), Some("byName"));
        assert_eq!(id_of(for_column(&[], "In Progress", &[])), None);
    }

    #[test]
    fn a_category_lane_moves_by_its_category() {
        let transitions = [transition("1", "To Do", "1", "new"), transition("3", "Finished", "3", "done")];
        assert_eq!(id_of(for_category(&transitions, BoardCategory::Done)), Some("3"));
        assert_eq!(id_of(for_category(&transitions, BoardCategory::InProgress)), None);
    }
}
