//! A panel put aside while another tab is in use, and brought back as it was
//! left. Apart from `panels.rs` to keep it in budget.

use super::Panel;

impl Panel {
    /// The docked terminal and a live log let go of what nobody reads
    /// meanwhile; the terminal lives on in the daemon, and the log is followed
    /// again on the way back.
    pub(in crate::tui) fn shelve(&mut self) {
        if let Some(tasks) = &mut self.tasks {
            tasks.dock.let_go();
        }
        self.docker.let_go();
    }

    /// What changed meanwhile is read again, keeping the row, its open files
    /// and the scroll.
    pub(in crate::tui) async fn resume(&mut self) {
        // Docker and Notes come back on what they showed and read it again
        // off the loop: the tab draws before its list arrives.
        match super::listed::lists_off_loop(self.tab) {
            true => self.start_listing(),
            false => self.refresh(true).await,
        }
        self.load_detail().await;
    }
}
