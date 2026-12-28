//! The Rules tab, as the app's Rules panel has it: the global rules, then
//! every project with all of its own. What the tree holds, its order, which
//! rules each project's tasks and reviews use and which project a task's
//! worktree belongs to are the core's (`bento_review::rules`, asked through
//! `rules.*`): this only paints it and sends what was pressed. `e`/Enter edits
//! the rule in the user's editor, `n` writes a new one where the cursor is,
//! `t`/`r` turn it on or off for tasks or reviews, `a` writes the project's
//! rules into its open tasks again, `d` deletes it once asked.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use serde_json::{json, Value};

use super::{editor, Panel};
use crate::i18n::{t, tf};
use crate::tui::delete_task::{self, Answer};
use crate::tui::listing::Entry;
use crate::tui::sidebar::{self, ItemStatus, RailGroup, SidebarItem};

/// Where a rule lives: `None` the global ones.
type Folder = Option<String>;

/// A rule as the rail has it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rule {
    pub(super) folder: Folder,
    pub(super) name: String,
}

#[derive(Default)]
pub(in crate::tui) struct RulesState {
    /// The rail's rows, one per rule, in the tree's order.
    rules: Vec<Rule>,
    /// Each group's name and run of rows: the global ones, then each project.
    groups: Vec<(String, std::ops::Range<usize>, Folder)>,
    /// The new rule's name being typed, and where it goes.
    pub(super) naming: Option<(Folder, String)>,
    /// The rule asked about deleting.
    pub(super) deleting: Option<Rule>,
    /// The rule the loop hands to the editor, which needs the screen.
    pub(super) pending: Option<Rule>,
}

impl RulesState {
    /// Typing a name or answering the delete question: keys are theirs.
    pub(super) fn busy(&self) -> bool {
        self.naming.is_some() || self.deleting.is_some()
    }

    /// Keeps the tree the daemon answered (`rules.tree`) as the rail's rows.
    fn listed(&mut self, data: &Value) -> Vec<Entry> {
        let mut entries = Vec::new();
        self.rules.clear();
        self.groups.clear();
        let names = |value: &Value| -> Vec<String> {
            value.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(|name| name.as_str().map(str::to_string)).collect()
        };

        let start = entries.len();
        for name in names(&data["global"]) {
            entries.push(entry(&None, &name, t("todos los proyectos").to_string()));
            self.rules.push(Rule { folder: None, name });
        }
        self.groups.push((t("Globales").to_string(), start..entries.len(), None));

        for project in data["projects"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let path = project["path"].as_str().unwrap_or_default().to_string();
            let folder = Some(path.clone());
            let start = entries.len();
            for name in names(&project["rules"]) {
                let used = tf("tareas {task} · review {review}", &[("task", &position(project, "task", &name)), ("review", &position(project, "review", &name))]);
                entries.push(entry(&folder, &name, used));
                self.rules.push(Rule { folder: folder.clone(), name });
            }
            let shown = project["name"].as_str().unwrap_or(&path);
            let current = data["current"].as_str() == Some(path.as_str());
            let marker = if current { " ●" } else { "" };
            self.groups.push((format!("{shown}{marker}"), start..entries.len(), folder));
        }
        entries
    }

    fn rule(&self, index: usize) -> Option<&Rule> {
        self.rules.get(index)
    }

    /// Where a new rule goes: the group the cursor is in, global when none.
    fn folder_at(&self, index: usize) -> Folder {
        let group = self.groups.iter().find(|(_, range, _)| range.contains(&index));
        group.and_then(|(_, _, folder)| folder.clone())
    }
}

/// The key a rule's row is found by: its folder and name.
fn key_of(folder: &Folder, name: &str) -> String {
    format!("{}\u{0}{name}", folder.as_deref().unwrap_or(""))
}

fn entry(folder: &Folder, name: &str, detail: String) -> Entry {
    Entry { key: key_of(folder, name), item: SidebarItem::new(name.to_string(), detail, ItemStatus::Idle), body: None }
}

/// Where the core put the rule for `kind`: its number, or `-` when not used.
fn position(project: &Value, kind: &str, name: &str) -> String {
    let choices = project[kind].as_array().map(Vec::as_slice).unwrap_or_default();
    let chosen = choices.iter().find(|choice| choice["name"] == name).and_then(|choice| choice["position"].as_u64());
    chosen.map_or_else(|| "-".to_string(), |at| at.to_string())
}

/// A request for `cmd` about a rule of `folder`: no `cwd` is the global ones.
fn request(cmd: &str, folder: &Folder) -> Value {
    let mut body = json!({ "id": "1", "cmd": cmd });
    if let Some(path) = folder {
        body["cwd"] = json!(path);
    }
    body
}

impl Panel {
    pub(super) fn rules_listed(&mut self, data: &Value) -> Vec<Entry> {
        self.rules.as_mut().map(|rules| rules.listed(data)).unwrap_or_default()
    }

    pub(super) fn rule_groups(&self) -> Vec<RailGroup<'_>> {
        let Some(rules) = &self.rules else { return Vec::new() };
        rules.groups.iter().map(|(name, items, _)| RailGroup { name, items: items.clone(), folded: false }).collect()
    }

    pub(super) fn rules_layout(&self) -> Option<Vec<(sidebar::Slot, u16, u16)>> {
        self.rules.as_ref()?;
        let items: Vec<SidebarItem> = self.entries.iter().map(|entry| entry.item.clone()).collect();
        Some(sidebar::slots(&items, &self.rule_groups()))
    }

    fn picked_rule(&self) -> Option<Rule> {
        self.rules.as_ref()?.rule(self.browser.selected).cloned()
    }

    /// The rule picked, read from the core and drawn as markdown.
    pub(super) async fn rule_detail(&mut self) -> bool {
        if self.rules.is_none() {
            return false;
        }
        let Some(rule) = self.picked_rule() else {
            self.detail.set(Vec::new());
            return true;
        };
        let mut body = request("rules.get", &rule.folder);
        body["title"] = json!(rule.name);
        match crate::request_data(body).await {
            Ok(text) => self.detail.set(crate::tui::drawer::markdown::lines(text.as_str().unwrap_or_default())),
            Err(error) => self.status = error.to_string(),
        }
        true
    }

    /// The rail's foot: the name being typed, the delete question, or the keys.
    pub(super) fn rules_footer(&self) -> Option<Vec<Line<'static>>> {
        let rules = self.rules.as_ref()?;
        if let Some(rule) = &rules.deleting {
            return Some(delete_task::question(t("¿Eliminar la regla?"), rule.name.clone(), Vec::new()));
        }
        let dim = Style::new().fg(Color::DarkGray);
        let Some((_, name)) = &rules.naming else {
            return Some(vec![Line::raw(""), Line::from(Span::styled(t("+ Nueva regla… (n)"), dim))]);
        };
        Some(vec![Line::raw(""), Line::from(vec![Span::raw(t("Nombre: ")), Span::raw(format!("{name}▏"))]), Line::from(Span::styled(t("↵ crear · esc cancelar"), dim))])
    }

    /// A key of the Rules tab. True when it was one.
    pub(super) async fn rules_key(&mut self, key: KeyEvent) -> bool {
        let Some(rules) = &mut self.rules else { return false };
        if let Some(rule) = rules.deleting.clone() {
            match delete_task::answer(key.code) {
                Answer::Waiting => {}
                Answer::No => rules.deleting = None,
                Answer::Yes => {
                    rules.deleting = None;
                    let mut body = request("rules.delete", &rule.folder);
                    body["title"] = json!(rule.name);
                    self.rules_sent(body, t("✓ Regla eliminada")).await;
                }
            }
            return true;
        }
        if let Some((folder, name)) = &mut rules.naming {
            match key.code {
                KeyCode::Char(c) => name.push(c),
                KeyCode::Backspace => {
                    name.pop();
                }
                KeyCode::Esc => rules.naming = None,
                KeyCode::Enter => {
                    let rule = Rule { folder: folder.clone(), name: name.trim().to_string() };
                    rules.naming = None;
                    rules.pending = (!rule.name.is_empty()).then_some(rule);
                }
                _ => {}
            }
            return true;
        }
        let selected = self.browser.selected;
        let picked = self.picked_rule();
        let Some(rules) = &mut self.rules else { return false };
        match (key.code, picked) {
            (KeyCode::Char('n'), _) => rules.naming = Some((rules.folder_at(selected), String::new())),
            (KeyCode::Char('e') | KeyCode::Enter, Some(rule)) => rules.pending = Some(rule),
            (KeyCode::Char('d'), Some(rule)) => rules.deleting = Some(rule),
            (KeyCode::Char(kind @ ('t' | 'r')), Some(Rule { folder: Some(path), name })) => self.toggle_rule(&path, kind, &name).await,
            (KeyCode::Char('a'), Some(Rule { folder: Some(path), .. })) => self.apply_rules(&path).await,
            _ => return false,
        }
        true
    }

    /// Turns the rule on or off for tasks (`t`) or reviews (`r`): the core
    /// knows whether it is on and where it goes in the order.
    async fn toggle_rule(&mut self, path: &str, kind: char, name: &str) {
        let kind = if kind == 't' { "task" } else { "review" };
        let view = crate::request_data(json!({ "id": "1", "cmd": "rules.overview", "cwd": path })).await;
        let chosen = view.ok().and_then(|view| {
            let choices = view[kind].as_array()?.clone();
            let found = choices.into_iter().find(|choice| choice["name"] == name)?;
            Some(!found["position"].is_null())
        });
        let choice = json!({ "kind": kind, "name": name, "chosen": !chosen.unwrap_or(false) }).to_string();
        let body = json!({ "id": "1", "cmd": "rules.choose", "cwd": path, "data": choice });
        self.rules_sent(body, t("✓ Hecho")).await;
    }

    async fn apply_rules(&mut self, path: &str) {
        let body = json!({ "id": "1", "cmd": "rules.applyOpen", "cwd": path });
        match crate::request_data(body).await {
            Ok(rows) => {
                let count = rows.as_array().map_or(0, Vec::len);
                self.notice = tf("✓ Reglas escritas en {count} tareas", &[("count", &count)]);
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    /// Sends a change and shows the tree again.
    async fn rules_sent(&mut self, body: Value, done: &str) {
        if let Err(error) = crate::request_data(body).await {
            self.status = error.to_string();
            return;
        }
        self.notice = done.to_string();
        self.list_now().await;
        let _ = self.rule_detail().await;
    }

    /// The rule asked for, in the editor; saved by the daemon if it changed.
    pub(in crate::tui) async fn run_rule_edit(&mut self, terminal: &mut ratatui::DefaultTerminal, events: &mut crossterm::event::EventStream) -> std::io::Result<()> {
        let Some(rule) = self.rules.as_mut().and_then(|rules| rules.pending.take()) else { return Ok(()) };
        let mut get = request("rules.get", &rule.folder);
        get["title"] = json!(rule.name);
        let before = crate::request_data(get).await.ok().and_then(|text| text.as_str().map(str::to_string)).unwrap_or_default();
        let file = editor::scratch_file(&format!("rule-{}.md", rule.name));
        if let Err(error) = std::fs::write(&file, &before) {
            self.status = error.to_string();
            return Ok(());
        }
        if let Err(message) = editor::run(terminal, events, &file).await? {
            self.status = message;
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let after = std::fs::read_to_string(&file).unwrap_or_else(|_| before.clone());
        let is_new = before.is_empty();
        if after == before && !is_new {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let mut save = request("rules.save", &rule.folder);
        save["title"] = json!(rule.name);
        save["data"] = json!(after);
        if let Err(error) = crate::request_data(save).await {
            self.status = tf("No se guardó la regla ({error}); tu texto está en {file}", &[("error", &error), ("file", &file.display())]);
            return Ok(());
        }
        let _ = std::fs::remove_file(&file);
        self.notice = t("✓ Regla guardada").into();
        self.list_now().await;
        self.browser.selected = crate::tui::listing::reselect(&self.entries, Some(&key_of(&rule.folder, &rule.name)), self.browser.selected);
        let _ = self.rule_detail().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Value {
        json!({
            "global": ["agents"],
            "current": "/code/ivoz",
            "projects": [
                { "path": "/code/ivoz", "name": "ivoz", "rules": ["a", "b"],
                  "task": [{ "name": "b", "position": 1 }, { "name": "a", "position": null }],
                  "review": [{ "name": "a", "position": null }, { "name": "b", "position": null }] },
                { "path": "/code/aps", "name": "aps", "rules": [], "task": [], "review": [] }
            ]
        })
    }

    #[test]
    fn the_rail_paints_the_cores_tree_global_first_then_each_project() {
        let mut state = RulesState::default();
        let entries = state.listed(&tree());

        let labels: Vec<&str> = entries.iter().map(|entry| entry.item.label.as_str()).collect();
        assert_eq!(labels, vec!["agents", "a", "b"]);
        let groups: Vec<(&str, std::ops::Range<usize>)> = state.groups.iter().map(|(name, range, _)| (name.as_str(), range.clone())).collect();
        assert_eq!(groups, vec![("Globales", 0..1), ("ivoz ●", 1..3), ("aps", 3..3)]);
        assert_eq!(entries[2].item.detail, "tareas 1 · review -");
    }

    #[test]
    fn a_new_rule_goes_where_the_cursor_is() {
        let mut state = RulesState::default();
        state.listed(&tree());
        assert_eq!(state.folder_at(0), None);
        assert_eq!(state.folder_at(2), Some("/code/ivoz".to_string()));
    }

    #[test]
    fn a_rule_of_a_project_is_asked_about_with_its_folder_and_a_global_one_without() {
        assert_eq!(request("rules.get", &Some("/code/ivoz".into()))["cwd"], "/code/ivoz");
        assert!(request("rules.get", &None).get("cwd").is_none());
    }
}
