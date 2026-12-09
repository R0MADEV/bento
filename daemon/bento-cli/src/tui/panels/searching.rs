//! The search across the task's files wired into the panel: `/` on the
//! changed files (or Ctrl+F anywhere in Tasks) puts the box on the pane's top
//! edge, matches are marked in the code as you type, and ↵/↓ and ↑ go from
//! result to result: into the diff, marked, or a look at the file when the
//! diff does not show it. Apart from `panels.rs` to keep it in budget.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Panel;
use crate::tui::code_search::{self, CodeSearch, Did};
use bento_review::grep::Found;
use crate::i18n::tf;

impl Panel {
    /// True when the search had the key, opening it included.
    pub(super) fn search_key(&mut self, key: KeyEvent) -> bool {
        let Some(tasks) = &mut self.tasks else { return false };
        let Some(search) = &mut tasks.search else {
            let is_ctrl_f = key.code == KeyCode::Char('f') && key.modifiers.contains(KeyModifiers::CONTROL);
            let is_slash_on_files = tasks.focus_changes && key.code == KeyCode::Char('/');
            if !(is_ctrl_f || is_slash_on_files) {
                return false;
            }
            tasks.search = Some(CodeSearch::new());
            return true;
        };
        match search.key(key.code, Instant::now()) {
            Did::Nothing => {}
            Did::Close => tasks.search = None,
            Did::Go(found) => self.go_to(found),
        }
        true
    }

    /// The typing paused: the task's files are searched for what it says.
    pub(super) fn search_due(&mut self) {
        let task = self.selected().map(|entry| entry.key.clone()).unwrap_or_default();
        let Some(tasks) = &mut self.tasks else { return };
        let Some(query) = tasks.search.as_mut().and_then(|search| search.take_due(Instant::now())) else { return };
        code_search::spawn_search(tasks.searched.0.clone(), task, query);
    }

    /// Into the diff on the line found, marked, when the diff shows it; else
    /// a look at the file around it, in the same pane.
    fn go_to(&mut self, found: Found) {
        let task = self.selected().map(|entry| entry.key.clone()).unwrap_or_default();
        let (width, height) = self.pane.get();
        let Some(tasks) = &mut self.tasks else { return };
        if let Some(line) = tasks.changes.reveal(width, &found.path, found.line) {
            tasks.changes.spot = Some((found.path.clone(), found.line));
            tasks.focus_changes = true;
            // The line a third of the way down, with what comes before it in sight.
            let scroll = line.saturating_sub(usize::from(height / 3));
            self.browser.scroll = u16::try_from(scroll).unwrap_or(u16::MAX);
            self.clamp_scroll();
            return;
        }
        let file = std::path::Path::new(&task).join(&found.path);
        let Some(search) = &mut tasks.search else { return };
        match std::fs::read_to_string(&file) {
            Ok(text) => search.look = Some(code_search::look(found, &text)),
            Err(error) => self.status = tf("No se pudo leer {path}: {error}", &[("path", &found.path), ("error", &error)]),
        }
    }
}
