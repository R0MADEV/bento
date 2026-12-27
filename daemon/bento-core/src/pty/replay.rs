//! What a client is sent to show a terminal as it is now: on attaching, and
//! after it fell so far behind that output went by without it.

use super::PtyManager;

/// Resets the client's terminal before the replay, so what it painted from a
/// stream with a gap in it doesn't stay under what comes next.
pub const FULL_RESET: &str = "\x1bc";

impl PtyManager {
    /// What a client that fell behind is sent instead of the output it missed:
    /// a reset and then the terminal as it is now.
    pub fn catch_up(&self, id: &str) -> Option<String> {
        Some(format!("{FULL_RESET}{}", self.scrollback(id)?))
    }

    /// Recent output for a terminal, so a (re)attaching client can be primed.
    /// Built with only this terminal's buffers held: holding every terminal's
    /// lock through it made a keystroke to any other terminal wait.
    pub fn scrollback(&self, id: &str) -> Option<String> {
        let (modes, scrollback, screen) = {
            let guard = self.instances.lock().unwrap();
            let instance = guard.get(id)?;
            (instance.modes.clone(), instance.scrollback.clone(), instance.screen.clone())
        };
        let restore = modes.lock().unwrap().restore();
        let recent = scrollback.lock().unwrap().clone();
        let replay = screen.lock().unwrap().replay(&recent);
        Some(format!("{restore}{replay}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty::OpenOptions;

    /// A client that lagged was cut off (the desktop and the CLI stopped
    /// updating that terminal) or skipped the output it missed (the phone
    /// showed a garbled screen until the next full repaint).
    #[cfg(unix)]
    #[test]
    fn a_client_that_fell_behind_is_sent_a_reset_and_the_screen_as_it_is() {
        let manager = PtyManager::new();
        let opts = OpenOptions {
            id: Some("pty-behind".into()),
            command: Some(vec!["/bin/sh".into(), "-c".into(), "printf caught-up; sleep 5".into()]),
            ..OpenOptions::default()
        };
        manager.open(opts).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut replay = String::new();
        while std::time::Instant::now() < deadline {
            replay = manager.catch_up("pty-behind").unwrap_or_default();
            if replay.contains("caught-up") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = manager.close("pty-behind");
        assert!(replay.starts_with(FULL_RESET), "replay: {replay:?}");
        assert!(replay.contains("caught-up"), "replay: {replay:?}");
    }

    #[test]
    fn a_terminal_that_is_gone_has_nothing_to_catch_up_on() {
        assert_eq!(PtyManager::new().catch_up("pty-none"), None);
    }
}
