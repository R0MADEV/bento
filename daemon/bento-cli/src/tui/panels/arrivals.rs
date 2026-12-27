//! What a tab gets from the background, applied as it comes. Apart
//! from `panels.rs` to keep it in budget.

use super::Panel;
use crate::tui::tasks::{self, TasksState};

impl Panel {
    /// What the tab waits for besides keys and the tick, applied as it
    /// comes: nothing slow ever runs on this loop.
    pub(in crate::tui) async fn background(&mut self) {
        // The picked row's detail, once it stays picked, or whatever else comes.
        let due = self.settle.deadline();
        tokio::select! {
            _ = crate::tui::settle::until(due) => self.settled().await,
            _ = self.arrivals() => {}
        }
    }

    async fn arrivals(&mut self) {
        if let Some(jira) = &mut self.jira {
            let arrival = jira.arrival().await;
            self.jira_arrived(arrival).await;
            return;
        }
        let Some(tasks) = &mut self.tasks else {
            // Docker's live log, its logs, a container acted on, or the list.
            let (docker, listing, logs_in, acted) = (&mut self.docker, &mut self.listing, &mut self.logs_in, &mut self.acted);
            tokio::select! {
                arrival = docker.arrival() => self.log_arrived(arrival),
                listed = listing.arrived() => self.listed(listed).await,
                (key, logs) = logs_in.arrived() => self.logs_arrived(&key, logs),
                done = acted.arrived() => self.container_done(done).await,
            }
            return;
        };
        match tasks.background().await {
            tasks::Arrival::Dock => {}
            tasks::Arrival::Created(created) => self.task_created(created).await,
            tasks::Arrival::Deleted(deleted) => self.task_deleted(deleted).await,
            tasks::Arrival::SearchDue => self.search_due(),
            tasks::Arrival::Searched((query, found)) => {
                if let Some(search) = self.tasks.as_mut().and_then(|tasks| tasks.search.as_mut()) {
                    search.arrived(&query, found);
                }
            }
            tasks::Arrival::Rows(error) => {
                self.status = error.unwrap_or_default();
                let wanted = self.tasks.as_mut().and_then(TasksState::take_wanted);
                let previous = wanted.or_else(|| self.selected().map(|entry| entry.key.clone()));
                self.rebuild();
                self.reselect(previous).await;
            }
            tasks::Arrival::Changes(error) => {
                if let Some(error) = error {
                    self.status = error;
                }
                self.clamp_scroll();
            }
        }
    }
}
