//! The log the Docker tab shows: read once, or followed as it is written
//! (`f`), and whole or only its errors (`e`). Followed by the core, as the
//! app does (`bento_docker::log_follow`).

use std::collections::VecDeque;

use bento_docker::log_follow::{self, Follow, LogLine};
use ratatui::text::Line;
use tokio::sync::mpsc;

/// Lines a live log starts from, and how many it keeps: older ones go.
const TAIL: u32 = 200;
const KEPT: usize = 1000;
/// Lines taken at once when they pile up, for one drawing.
const BATCH: usize = 256;

#[derive(Default)]
pub(super) struct DockerLog {
    /// Only the errors, each with its trace.
    pub(super) errors_only: bool,
    /// Following is on: each container picked is followed.
    pub(super) following: bool,
    live: Option<Live>,
}

struct Live {
    lines: VecDeque<LogLine>,
    arriving: mpsc::Receiver<LogLine>,
    /// Stops its `docker` when the log is left.
    _follow: Option<Follow>,
}

/// What a live log brought.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Arrival {
    Lines,
    /// The container is not writing any more: it stopped.
    Ended,
}

impl DockerLog {
    /// Whether a log is being written on screen right now.
    pub(super) fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Follows `container` instead of whatever was followed.
    pub(super) fn follow(&mut self, container: &str) -> Result<(), String> {
        self.live = None;
        let (tx, rx) = mpsc::channel(BATCH);
        // Waits when the panel is behind, so a log that pours does not pile up.
        let follow = log_follow::container(container, TAIL, log_follow::one_by_one(move |line| tx.blocking_send(line).is_ok()))?;
        self.live = Some(Live { lines: VecDeque::new(), arriving: rx, _follow: Some(follow) });
        Ok(())
    }

    /// Lets go of the log: its `docker` stops with it.
    pub(super) fn let_go(&mut self) {
        self.live = None;
    }

    /// Waits for what the live log writes next; forever when there is none.
    pub(super) async fn arrival(&mut self) -> Arrival {
        let Some(live) = &mut self.live else { return std::future::pending().await };
        let Some(first) = live.arriving.recv().await else {
            self.live = None;
            return Arrival::Ended;
        };
        live.lines.push_back(first);
        for _ in 1..BATCH {
            let Ok(line) = live.arriving.try_recv() else { break };
            live.lines.push_back(line);
        }
        while live.lines.len() > KEPT {
            live.lines.pop_front();
        }
        Arrival::Lines
    }

    /// The live log as it is to be shown; none when there is none.
    pub(super) fn lines(&self) -> Option<Vec<Line<'static>>> {
        let live = self.live.as_ref()?;
        let mut shown = Vec::new();
        for line in &live.lines {
            if self.errors_only && !line.is_error {
                continue;
            }
            shown.push(Line::raw(line.text.clone()));
        }
        Some(shown)
    }
}

/// Where the pane is after lines came in: still on the end if it was there,
/// and where the user left it otherwise.
pub(super) fn scroll_after(scroll: u16, end_before: u16, end_now: u16) -> u16 {
    if scroll >= end_before {
        return end_now;
    }
    scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, is_error: bool) -> LogLine {
        LogLine { text: text.into(), is_error }
    }

    fn live() -> (DockerLog, mpsc::Sender<LogLine>) {
        let (tx, arriving) = mpsc::channel(BATCH);
        let live = Live { lines: VecDeque::new(), arriving, _follow: None };
        (DockerLog { live: Some(live), following: true, errors_only: false }, tx)
    }

    fn shown(log: &DockerLog) -> Vec<String> {
        let mut out = Vec::new();
        for line in log.lines().unwrap_or_default() {
            out.push(line.to_string());
        }
        out
    }

    #[tokio::test]
    async fn what_piled_up_comes_at_once_and_the_errors_can_be_asked_for_at_any_time() {
        let (mut log, tx) = live();
        for (text, is_error) in [("GET / 200", false), ("[ERROR] boom", true), ("    at main.rs:3", true)] {
            tx.send(line(text, is_error)).await.unwrap();
        }
        assert_eq!(log.arrival().await, Arrival::Lines);
        assert_eq!(shown(&log), ["GET / 200", "[ERROR] boom", "    at main.rs:3"]);
        log.errors_only = true;
        assert_eq!(shown(&log), ["[ERROR] boom", "    at main.rs:3"]);
    }

    #[tokio::test]
    async fn only_the_newest_lines_are_kept() {
        let (mut log, tx) = live();
        tokio::spawn(async move {
            for n in 0..KEPT + 5 {
                tx.send(line(&n.to_string(), false)).await.unwrap();
            }
        });
        while log.arrival().await == Arrival::Lines {
            if shown(&log).last().is_some_and(|last| *last == (KEPT + 4).to_string()) {
                break;
            }
        }
        let shown = shown(&log);
        assert_eq!((shown.len(), shown[0].as_str()), (KEPT, "5"));
    }

    #[tokio::test]
    async fn a_container_that_stops_ends_it_with_following_still_on() {
        let (mut log, tx) = live();
        drop(tx);
        assert_eq!(log.arrival().await, Arrival::Ended);
        assert!(!log.is_live());
        assert!(log.following, "starting it again follows it again");
    }

    #[test]
    fn the_end_is_followed_but_reading_back_is_not_disturbed() {
        assert_eq!(scroll_after(40, 40, 55), 55);
        assert_eq!(scroll_after(u16::MAX, 40, 55), 55, "opened on its end, before being laid out");
        assert_eq!(scroll_after(12, 40, 55), 12);
        assert_eq!(scroll_after(50, 50, 30), 30, "and stays on it when there is less to show");
    }
}
