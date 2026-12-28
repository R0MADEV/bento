//! `?`: every key of the place, filling the pane, so none depends on fitting
//! on its top edge. Apart from `panels.rs` to keep it in budget.

use crossterm::event::{KeyCode, KeyEvent};

use super::Panel;
use crate::tui::nav::Tab;
use crate::tui::shortcuts::Place;

impl Panel {
    /// Where the keyboard is, for its keys.
    pub(super) fn place(&self, focus_changes: bool) -> Place {
        match self.tab {
            Tab::Tasks if focus_changes => Place::TaskCode,
            Tab::Tasks => Place::TaskList,
            Tab::Docker => Place::Docker,
            Tab::Jira => Place::Jira,
            Tab::Rules => Place::Rules,
            _ => Place::Notes,
        }
    }

    /// `?` opens the keys, `?` or Esc close them; while they show, other
    /// keys wait. Typing in a box, `?` is a letter. True when it was theirs.
    pub(super) fn help_key(&mut self, key: KeyEvent) -> bool {
        let is_question = key.code == KeyCode::Char('?');
        if self.help {
            if is_question || key.code == KeyCode::Esc {
                self.help = false;
            }
            return true;
        }
        let opens = is_question && !self.typing();
        if opens {
            self.help = true;
        }
        opens
    }
}
