//! What the daemon answers for the Tasks, Docker and Notes tabs, turned into
//! rail rows. The data is the daemon's (`tasks.list`, `docker.list`,
//! `notes.list`), the same the app and the phone draw from; this only words it.

use serde_json::Value;

pub(super) mod jira;
pub(super) mod jira_board;
pub(super) mod note;

use super::sidebar::{ItemStatus, SidebarItem};

/// A rail row and what it stands for: the worktree path, container name or
/// note file the actions and the detail are asked about.
pub(super) struct Entry {
    pub(super) key: String,
    pub(super) item: SidebarItem,
    /// The detail when the list already carries it (a note's text).
    pub(super) body: Option<String>,
}

fn rows(data: &Value) -> &[Value] {
    data.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn dot(on: bool) -> ItemStatus {
    if on { ItemStatus::Active } else { ItemStatus::Idle }
}

/// The repositories whose tasks are listed: the projects shared with the app
/// (`bento_core::task_repos`), or the folder the CLI started in when there
/// are none yet.
pub(super) fn task_repos(shared: Option<Vec<String>>, cwd: &str) -> Vec<String> {
    shared.filter(|repos| !repos.is_empty()).unwrap_or_else(|| vec![cwd.to_string()])
}


pub(super) fn container_entries(data: &Value) -> Vec<Entry> {
    rows(data)
        .iter()
        .map(|container| {
            let name = text(container, "name").to_string();
            let detail = format!("{} · {}", text(container, "image"), text(container, "status"));
            let item = SidebarItem::new(name.clone(), detail, dot(is_running(container)));
            Entry { key: name, item, body: None }
        })
        .collect()
}

fn is_running(container: &Value) -> bool {
    text(container, "state") == "running"
}

pub(super) fn note_entries(data: &Value) -> Vec<Entry> {
    rows(data).iter().map(|note| note_entry(text(note, "name"), text(note, "content"))).collect()
}

/// A note's row: named by its title, its category and tags under it, its
/// text kept for the pane.
pub(super) fn note_entry(name: &str, content: &str) -> Entry {
    let parsed = bento_notes::note::parse(content);
    let item = SidebarItem::new(bento_notes::note::title(&parsed), self::note::subtitle(&parsed), ItemStatus::Idle);
    Entry { key: name.to_string(), item, body: Some(content.to_string()) }
}

/// The command that flips a container: stop it if it runs, start it if not.
pub(super) fn toggle_command(entry: &Entry) -> &'static str {
    match entry.item.status {
        ItemStatus::Active => "docker.stop",
        _ => "docker.start",
    }
}

/// Where the selection lands after the list is fetched again: on the same
/// thing if it is still there, otherwise as close to where it was as fits.
pub(super) fn reselect(entries: &[Entry], previous: Option<&str>, selected: usize) -> usize {
    let same = entries.iter().position(|entry| Some(entry.key.as_str()) == previous);
    same.unwrap_or_else(|| selected.min(entries.len().saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn labels(entries: &[Entry]) -> Vec<(&str, &str, &str)> {
        entries.iter().map(|e| (e.key.as_str(), e.item.label.as_str(), e.item.detail.as_str())).collect()
    }

    #[test]
    fn the_tasks_come_from_the_shared_projects_or_else_from_where_it_started() {
        let shared = Some(vec!["/r/deitu".to_string(), "/r/ivoz".to_string()]);
        assert_eq!(task_repos(shared, "/aqui"), ["/r/deitu", "/r/ivoz"]);
        assert_eq!(task_repos(Some(vec![]), "/aqui"), ["/aqui"]);
        assert_eq!(task_repos(None, "/aqui"), ["/aqui"]);
    }

    #[test]
    fn a_container_is_its_name_over_its_image_and_state() {
        let data = json!([
            { "name": "db", "image": "postgres:16", "status": "Up 2 hours", "state": "running" },
            { "name": "old", "image": "redis", "status": "Exited (0)", "state": "exited" },
        ]);
        let entries = container_entries(&data);
        assert_eq!(labels(&entries), [("db", "db", "postgres:16 · Up 2 hours"), ("old", "old", "redis · Exited (0)")]);
        assert!(entries[0].item.status == ItemStatus::Active);
        assert!(entries[1].item.status == ItemStatus::Idle);
        assert_eq!(toggle_command(&entries[0]), "docker.stop");
        assert_eq!(toggle_command(&entries[1]), "docker.start");
    }

    #[test]
    fn a_note_carries_its_text_for_the_detail() {
        let entries = note_entries(&json!([{ "name": "plan.md", "content": "# Plan\nuno\n" }]));
        assert_eq!(labels(&entries), [("plan.md", "Plan", "Sin categoría")]);
        assert_eq!(entries[0].body.as_deref(), Some("# Plan\nuno\n"));
    }

    #[test]
    fn nothing_from_the_daemon_is_an_empty_list() {
        assert!(container_entries(&Value::Null).is_empty());
        assert!(note_entries(&Value::Null).is_empty());
    }

    #[test]
    fn the_selection_follows_its_row_when_the_list_changes() {
        let entries = note_entries(&json!([{ "name": "a.md" }, { "name": "b.md" }, { "name": "c.md" }]));
        assert_eq!(reselect(&entries, Some("c.md"), 0), 2);
        assert_eq!(reselect(&entries, Some("gone.md"), 1), 1, "stays where it was");
        assert_eq!(reselect(&entries, Some("gone.md"), 7), 2, "clamped to the list");
        assert_eq!(reselect(&[], None, 3), 0);
    }

}
