//! "Eliminar tarea" wired into the panel: `d` on a task asks, `s` deletes it
//! in the background, and the list comes back without it. Apart from
//! `panels.rs` to keep it in budget.

use crossterm::event::KeyEvent;

use super::Panel;
use crate::tui::delete_task::{self, Answer, Deleted, Deleting};
use crate::i18n::{t, tf};

impl Panel {
    /// Asks about the task selected; the repo's own folder is not one.
    pub(super) fn start_deleting(&mut self) {
        let selected = self.selected().map(|entry| entry.key.clone());
        let Some(tasks) = &mut self.tasks else { return };
        let Some(row) = tasks.rows.iter().find(|row| Some(&row.path) == selected.as_ref()) else { return };
        if row.is_main {
            self.status = t("La carpeta del repo no es una tarea: no se elimina").into();
            return;
        }
        let deleting = Deleting { repo: row.repo.clone(), path: row.path.clone(), branch: row.branch.clone(), changes: row.facts.changes };
        tasks.deleting = Some(deleting);
    }

    /// True when the question had the key.
    pub(super) fn deleting_key(&mut self, key: KeyEvent) -> bool {
        let Some(tasks) = &mut self.tasks else { return false };
        let Some(deleting) = tasks.deleting.clone() else { return false };
        match deleting.key(key.code) {
            Answer::Waiting => {}
            Answer::No => tasks.deleting = None,
            Answer::Yes => {
                tasks.deleting = None;
                // The dock shows the selected task, the one going: its
                // terminal is about to close.
                tasks.dock.let_go();
                delete_task::spawn_delete(tasks.deleted.0.clone(), deleting.clone());
                self.notice = tf("Eliminando «{name}»…", &[("name", &deleting.branch.as_deref().unwrap_or(&deleting.path))]);
            }
        }
        true
    }

    /// The task gone: the list read again without it; or why it stayed.
    pub(super) async fn task_deleted(&mut self, deleted: Deleted) {
        self.notice.clear();
        match deleted {
            Ok(_) => {
                self.status.clear();
                self.notice = t("✓ Tarea eliminada").into();
                self.refresh(true).await;
            }
            Err(error) => self.status = error,
        }
    }
}
