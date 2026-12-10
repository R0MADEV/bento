//! The Notes tab's own state: the notes as the daemon lists them, the search
//! over them, the one asked about deleting and the edit waiting for the
//! editor. Their order, groups, search and titles are `bento_notes::note`'s,
//! the rule every client lists them by; this keeps what the rail is showing.

use std::ops::Range;

use bento_notes::note::{self, NamedNote};
use bento_notes::NoteFile;
use ratatui::text::Line;
use serde_json::Value;

use crate::tui::listing::{self, Entry};
use crate::i18n::t;

/// A note to open in the editor: one that exists, or a new one.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Edit {
    Open(String),
    New,
}

#[derive(Default)]
pub(in crate::tui) struct NotesState {
    /// In the order a list shows them, each with its text.
    notes: Vec<(NamedNote, String)>,
    pub(super) filter: String,
    pub(super) typing: bool,
    /// The note asked about deleting, by name.
    pub(super) deleting: Option<String>,
    /// The edit the panel's loop hands to the editor, which needs the screen.
    pub(super) pending: Option<Edit>,
}

/// The notes shown, in the rail's order, and each category's run of them.
pub(super) struct Grouped {
    order: Vec<usize>,
    pub(super) groups: Vec<(String, Range<usize>)>,
}

impl NotesState {
    /// Keeps the notes the daemon listed (`notes.list`), in a list's order.
    pub(super) fn listed(&mut self, data: &Value) {
        let files: Vec<NoteFile> = serde_json::from_value(data.clone()).unwrap_or_default();
        let content = |name: &str| files.iter().find(|file| file.name == name).map(|file| file.content.clone()).unwrap_or_default();
        self.notes = Vec::new();
        for named in note::listed(&files) {
            let text = content(&named.name);
            self.notes.push((named, text));
        }
    }

    /// The notes the search finds, by category, as the core groups them.
    pub(super) fn grouped(&self) -> Grouped {
        let notes: Vec<note::Note> = self.notes.iter().map(|(named, _)| named.note.clone()).collect();
        let mut grouped = Grouped { order: Vec::new(), groups: Vec::new() };
        for group in note::group(&notes, &self.filter) {
            let start = grouped.order.len();
            grouped.order.extend(group.notes.iter().map(|row| row.index as usize));
            grouped.groups.push((listing::note::category_label(&group.category).to_string(), start..grouped.order.len()));
        }
        grouped
    }

    /// The rail's rows, in the order `grouped` draws them.
    pub(super) fn entries(&self, grouped: &Grouped) -> Vec<Entry> {
        let mut entries = Vec::new();
        for &index in &grouped.order {
            let (named, text) = &self.notes[index];
            entries.push(listing::note_entry(&named.name, text));
        }
        entries
    }

    /// The search, as the line over the list.
    pub(super) fn header(&self) -> Vec<Line<'static>> {
        vec![crate::tui::rail_filter::line(&self.filter, self.typing, t("⌕ Buscar notas… (/)"))]
    }

    /// Typing the search or answering the delete question: keys are theirs.
    pub(super) fn busy(&self) -> bool {
        self.typing || self.deleting.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> NotesState {
        let mut state = NotesState::default();
        state.listed(&json!([
            { "name": "b.md", "content": "---\ntitle: zeta\ncategory: Ia\ntags: claude\n---\nuno" },
            { "name": "a.md", "content": "# Lista de la compra\nleche" },
            { "name": "c.md", "content": "---\ntitle: alfa\ncategory: Ia\ntags: \n---\ndos" },
        ]));
        state
    }

    fn rail(state: &NotesState) -> Vec<(String, Vec<String>)> {
        let grouped = state.grouped();
        let entries = state.entries(&grouped);
        let mut rail = Vec::new();
        for (name, range) in &grouped.groups {
            let mut labels = Vec::new();
            for entry in &entries[range.clone()] {
                labels.push(entry.item.label.clone());
            }
            rail.push((name.clone(), labels));
        }
        rail
    }

    #[test]
    fn the_rail_shows_the_core_s_groups_with_its_own_word_for_none() {
        let expected = vec![("Ia".to_string(), vec!["alfa".to_string(), "zeta".to_string()]), ("Sin categoría".to_string(), vec!["Lista de la compra".to_string()])];
        assert_eq!(rail(&state()), expected);
    }

    #[test]
    fn the_search_narrows_the_rail() {
        let mut state = state();
        state.filter = "compra".into();
        assert_eq!(rail(&state), vec![("Sin categoría".to_string(), vec!["Lista de la compra".to_string()])]);
    }

    #[test]
    fn each_row_keeps_its_file_name_and_text() {
        let state = state();
        let entries = state.entries(&state.grouped());
        assert_eq!(entries[0].key, "c.md");
        assert!(entries[0].body.as_deref().unwrap_or_default().contains("title: alfa"));
    }
}
