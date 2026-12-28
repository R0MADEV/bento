//! The Notes tab wired into the panel, as the app's Notes panel has it:
//! notes grouped by category, `/` searches them, `n` writes a new one, `e` or
//! Enter edits the one picked in the user's editor, `d` deletes it once
//! asked. The daemon reads and writes them (`notes.*`). Apart from
//! `panels.rs` to keep it in budget.

use crossterm::event::{EventStream, KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use serde_json::{json, Value};

use bento_notes::note;

use super::notes_state::Edit;
use super::{editor, Panel};
use crate::tui::delete_task::{self, Answer};
use crate::tui::listing::{self, Entry};
use crate::tui::sidebar::{self, RailGroup, SidebarItem};
use crate::i18n::{t, tf};

impl Panel {
    /// The notes the daemon listed, kept for the search, as the rail's rows.
    pub(super) fn notes_listed(&mut self, data: &Value) -> Vec<Entry> {
        let Some(notes) = &mut self.notes else { return listing::note_entries(data) };
        notes.listed(data);
        notes.entries(&notes.grouped())
    }

    /// The categories over their notes, for drawing and for clicks.
    pub(super) fn note_groups(&self) -> Vec<(String, std::ops::Range<usize>)> {
        self.notes.as_ref().map(|notes| notes.grouped().groups).unwrap_or_default()
    }

    pub(super) fn notes_layout(&self) -> Option<Vec<(sidebar::Slot, u16, u16)>> {
        self.notes.as_ref()?;
        let groups = self.note_groups();
        let items: Vec<SidebarItem> = self.entries.iter().map(|entry| entry.item.clone()).collect();
        Some(sidebar::slots(&items, &rail_groups(&groups)))
    }

    /// The rail's foot: the question while deleting, or the way to a new one.
    pub(super) fn notes_footer(&self) -> Vec<Line<'static>> {
        if let Some(footer) = self.jira_footer() {
            return footer;
        }
        let Some(notes) = &self.notes else { return Vec::new() };
        let Some(name) = &notes.deleting else {
            return vec![Line::raw(""), Line::from(Span::styled(t("+ Nueva nota… (n)"), Style::new().fg(Color::DarkGray)))];
        };
        let title = self.entries.iter().find(|entry| &entry.key == name).map_or(name.clone(), |entry| entry.item.label.clone());
        delete_task::question(t("¿Eliminar la nota?"), title, Vec::new())
    }

    /// A key of the Notes tab. True when it was one.
    pub(super) async fn notes_key(&mut self, key: KeyEvent) -> bool {
        let Some(notes) = &mut self.notes else { return false };
        if let Some(name) = notes.deleting.clone() {
            match delete_task::answer(key.code) {
                Answer::Waiting => {}
                Answer::No => notes.deleting = None,
                Answer::Yes => {
                    notes.deleting = None;
                    self.delete_note(&name).await;
                }
            }
            return true;
        }
        if notes.typing {
            crate::tui::rail_filter::type_key(&mut notes.filter, &mut notes.typing, key.code);
            self.notes_filtered().await;
            return true;
        }
        let picked = self.selected().map(|entry| entry.key.clone());
        let Some(notes) = &mut self.notes else { return false };
        match (key.code, picked) {
            (KeyCode::Char('/'), _) => notes.typing = true,
            (KeyCode::Char('n'), _) => notes.pending = Some(Edit::New),
            (KeyCode::Char('e') | KeyCode::Enter, Some(name)) => notes.pending = Some(Edit::Open(name)),
            (KeyCode::Char('d'), Some(name)) => notes.deleting = Some(name),
            _ => return false,
        }
        true
    }

    /// A click on "+ Nueva nota…", the rail's last line inside its border.
    pub(super) fn click_new_note(&mut self, mouse: MouseEvent, rail_width: u16, rail_height: u16) -> bool {
        let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let is_on_it = mouse.column < rail_width && rail_height.saturating_sub(mouse.row) == 2;
        let Some(notes) = self.notes.as_mut().filter(|notes| notes.deleting.is_none()) else { return false };
        if !(is_click && is_on_it) {
            return false;
        }
        notes.pending = Some(Edit::New);
        true
    }

    /// The edit asked for, in the editor; what came back written by the
    /// daemon. A new note left as it started is not made.
    pub(in crate::tui) async fn run_pending_edit(&mut self, terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream) -> std::io::Result<()> {
        self.run_jira_edit(terminal, events).await?;
        self.run_rule_edit(terminal, events).await?;
        let Some(edit) = self.notes.as_mut().and_then(|notes| notes.pending.take()) else { return Ok(()) };
        let (name, before) = match edit {
            Edit::Open(name) => {
                let text = self.entries.iter().find(|entry| entry.key == name).and_then(|entry| entry.body.clone());
                (name, text.unwrap_or_default())
            }
            Edit::New => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                (note::new_name(now.as_millis()), note::serialize(&note::Note::default()))
            }
        };
        let file = editor::scratch_file(&name);
        if let Err(error) = std::fs::write(&file, &before) {
            self.status = tf("No se pudo preparar la nota: {error}", &[("error", &error)]);
            return Ok(());
        }
        if let Err(message) = editor::run(terminal, events, &file).await? {
            self.status = message;
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let after = std::fs::read_to_string(&file).unwrap_or_else(|_| before.clone());
        if after == before {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let request = json!({ "id": "1", "cmd": "notes.write", "path": name, "data": after });
        if let Err(error) = crate::request_data(request).await {
            // What was written stays where it was, to copy back by hand.
            self.status = tf("No se guardó la nota ({error}); tu texto está en {file}", &[("error", &error), ("file", &file.display())]);
            return Ok(());
        }
        let _ = std::fs::remove_file(&file);
        self.notice = t("✓ Nota guardada").into();
        self.refresh(true).await;
        self.browser.selected = listing::reselect(&self.entries, Some(&name), self.browser.selected);
        self.load_detail().await;
        Ok(())
    }

    /// The rail again after the search changed, on the same note if it is
    /// still shown.
    async fn notes_filtered(&mut self) {
        let previous = self.selected().map(|entry| entry.key.clone());
        let Some(notes) = &self.notes else { return };
        self.entries = notes.entries(&notes.grouped());
        self.browser.selected = listing::reselect(&self.entries, previous.as_deref(), 0);
        self.load_detail().await;
    }

    async fn delete_note(&mut self, name: &str) {
        let request = json!({ "id": "1", "cmd": "notes.delete", "path": name });
        if let Err(error) = crate::request_data(request).await {
            self.status = tf("No se pudo eliminar: {error}", &[("error", &error)]);
            return;
        }
        self.notice = t("✓ Nota eliminada").into();
        self.refresh(true).await;
        self.load_detail().await;
    }
}

/// The categories as the rail's groups; they do not fold, as in the app.
pub(super) fn rail_groups(groups: &[(String, std::ops::Range<usize>)]) -> Vec<RailGroup<'_>> {
    groups.iter().map(|(name, items)| RailGroup { name, items: items.clone(), folded: false }).collect()
}
