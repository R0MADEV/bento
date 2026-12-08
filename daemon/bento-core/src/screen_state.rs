//! What a terminal shows right now, kept by the daemon. A client that
//! (re)attaches is primed with the recent output, but a full-screen program
//! (herdr, vim, htop) paints its screen once and then only what changes: once
//! that first paint has scrolled out of the recent output, a late client drew
//! only the bits repainted since. On the alternate screen it is sent the
//! screen as it is instead; a shell keeps getting its recent output, which
//! holds the history it scrolls back through.

/// The screen as an emulator keeps it, fed the same output as the clients.
pub(crate) struct ScreenState {
    parser: vt100::Parser,
}

impl ScreenState {
    /// No scrollback of its own: the recent output already keeps one.
    pub(crate) fn new(rows: u16, cols: u16) -> Self {
        Self { parser: vt100::Parser::new(rows.max(1), cols.max(1), 0) }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    pub(crate) fn resize(&mut self, rows: u16, cols: u16) {
        self.parser.screen_mut().set_size(rows.max(1), cols.max(1));
    }

    /// What a client attaching now is sent after the modes: the screen
    /// itself for a full-screen program, else the recent output.
    pub(crate) fn replay(&self, recent: &[u8]) -> String {
        let screen = self.parser.screen();
        if !screen.alternate_screen() {
            return String::from_utf8_lossy(recent).into_owned();
        }
        String::from_utf8_lossy(&screen.state_formatted()).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a fresh terminal shows after being sent `bytes`.
    fn shown(bytes: &[u8], rows: u16, cols: u16) -> String {
        let mut client = vt100::Parser::new(rows, cols, 0);
        client.process(bytes);
        client.screen().contents()
    }

    #[test]
    fn a_full_screen_program_is_replayed_whole_however_long_ago_it_painted() {
        let mut state = ScreenState::new(5, 30);
        let first_paint = b"\x1b[?1049h\x1b[H\x1b[2JSIDEBAR | agents\r\nspaces  | claude\r\n".to_vec();
        state.feed(&first_paint);
        // Then only small repaints, far more than the recent output keeps.
        let repaint = b"\x1b[3;12Hidle".to_vec();
        for _ in 0..1000 {
            state.feed(&repaint);
        }
        let recent = repaint.repeat(10);
        let replay = state.replay(&recent);
        let screen = shown(replay.as_bytes(), 5, 30);
        assert!(screen.contains("SIDEBAR | agents"), "{screen:?}");
        assert!(screen.contains("spaces  | claude"), "{screen:?}");
        assert!(screen.contains("idle"), "{screen:?}");
    }

    #[test]
    fn a_shell_gets_its_recent_output_for_the_history() {
        let mut state = ScreenState::new(3, 20);
        state.feed(b"one\r\ntwo\r\nthree\r\nfour\r\n");
        assert_eq!(state.replay(b"three\r\nfour\r\n"), "three\r\nfour\r\n");
    }

    #[test]
    fn the_screen_follows_the_terminal_s_size() {
        let mut state = ScreenState::new(3, 10);
        state.resize(4, 40);
        state.feed(b"\x1b[?1049h\x1b[4;1Ha line as wide as forty columns, nearly");
        let screen = shown(state.replay(b"").as_bytes(), 4, 40);
        assert!(screen.contains("a line as wide as forty columns, nearly"), "{screen:?}");
    }
}
