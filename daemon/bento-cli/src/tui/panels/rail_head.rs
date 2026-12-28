//! What the rail shows over its list and how its rows lie, per tab: the
//! filter or source line on top, the layout clicks are matched against, and
//! whether a box on it has the keys. Apart from `panels.rs` to keep it in
//! budget.

use ratatui::text::Line;

use super::{jira_state, notes_state, Panel};
use crate::tui::sidebar::{self, SidebarItem};
use crate::tui::tasks::{self, TasksState};

impl Panel {
    pub(in crate::tui) fn typing(&self) -> bool {
        let notes_busy = self.notes.as_ref().is_some_and(notes_state::NotesState::busy);
        let jira_busy = self.jira.as_ref().is_some_and(jira_state::JiraState::busy);
        let rules_busy = self.rules.as_ref().is_some_and(super::rules_tab::RulesState::busy);
        notes_busy || jira_busy || rules_busy || self.tasks.as_ref().is_some_and(|tasks| tasks.typing || tasks.naming.is_some() || tasks.adding.is_some() || tasks.deleting.is_some() || tasks.search.is_some())
    }

    /// The rail's layout when its rows are not all alike (Tasks, Notes), for clicks.
    pub(in crate::tui) fn layout(&self) -> Option<Vec<(sidebar::Slot, u16, u16)>> {
        let Some(tasks) = self.tasks.as_ref() else { return self.notes_layout().or_else(|| self.rules_layout()) };
        let grouped = tasks.grouped();
        let items: Vec<SidebarItem> = self.entries.iter().map(|entry| entry.item.clone()).collect();
        Some(sidebar::slots(&items, &tasks::rail_groups(&grouped, tasks.folded())))
    }

    /// The lines over the rail's list: a tab's filter or source.
    pub(super) fn rail_header(&self) -> Vec<Line<'static>> {
        let tasks = self.tasks.as_ref().map(TasksState::header);
        let notes = || self.notes.as_ref().map(notes_state::NotesState::header);
        tasks.or_else(notes).unwrap_or_default()
    }

    pub(in crate::tui) fn header_lines(&self) -> u16 {
        self.rail_header().len() as u16
    }
}
