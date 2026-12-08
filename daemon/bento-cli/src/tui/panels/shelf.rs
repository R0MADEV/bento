//! A panel put aside while another tab is in use, and brought back as it was
//! left. Apart from `panels.rs` to keep it in budget.

use super::Panel;

impl Panel {
    /// The docked terminal lets go of its connection, which would pile up
    /// output nobody reads; the terminal itself lives on in the daemon.
    pub(in crate::tui) fn shelve(&mut self) {
        if let Some(tasks) = &mut self.tasks {
            tasks.dock.let_go();
        }
    }

    /// What changed meanwhile is read again, keeping the row, its open files
    /// and the scroll.
    pub(in crate::tui) async fn resume(&mut self) {
        self.refresh(true).await;
        self.load_detail().await;
    }
}
