//! The keys of an attached terminal: the few the CLI keeps for itself (all
//! function keys, since every letter belongs to the program inside) and the
//! bytes a real tty would send for the rest.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// F5 opens a new agent without leaving the terminal. It is free to reserve:
/// `key_event_to_bytes` maps only F1–F4, so F5 never reached the remote
/// program anyway.
pub(super) fn is_new_agent_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press && key.code == KeyCode::F(5)
}

/// How many lines to move the view, if this is a look-back key.
/// With Shift, because bare PgUp and PgDn belong to the program inside — a
/// `less` or an `htop` wants them.
pub(super) fn scrollback_keys(key: KeyEvent) -> Option<i32> {
    if key.kind != KeyEventKind::Press || !key.modifiers.contains(KeyModifiers::SHIFT) {
        return None;
    }
    match key.code {
        KeyCode::PageUp => Some(10),
        KeyCode::PageDown => Some(-10),
        _ => None,
    }
}

/// F3 opens the search and, with a query typed, jumps to the next match.
/// A function key because any letter belongs to the program inside.
pub(super) fn is_search_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press && key.code == KeyCode::F(3)
}

/// F12 returns to the list. While attached every other key belongs to the
/// remote program, so the way out has to be one almost nothing binds — and a
/// bare function key, unlike telnet's Ctrl+], is typable on every keyboard
/// layout (on a Spanish one "]" is already AltGr+"+").
pub(super) fn is_detach_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press && key.code == KeyCode::F(12)
}

/// Translates one crossterm `KeyEvent` into the raw bytes a real raw-mode
/// tty would have produced for it — the same byte shape `attach.rs`'s
/// `tokio::io::stdin()` loop received verbatim, needed here because
/// crossterm hands us structured events instead of raw bytes.
pub(super) fn key_event_to_bytes(key: KeyEvent) -> Vec<u8> {
    if key.kind != KeyEventKind::Press {
        return Vec::new();
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char(c) if ctrl => match c.to_ascii_lowercase() {
            c @ 'a'..='z' => vec![c as u8 - b'a' + 1],
            c @ '4'..='7' => vec![c as u8 - b'4' + 0x1C],
            ' ' => vec![0x00],
            _ => c.to_string().into_bytes(),
        },
        KeyCode::Char(c) => c.to_string().into_bytes(),
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::F(1) => b"\x1bOP".to_vec(),
        KeyCode::F(2) => b"\x1bOQ".to_vec(),
        KeyCode::F(3) => b"\x1bOR".to_vec(),
        KeyCode::F(4) => b"\x1bOS".to_vec(),
        _ => Vec::new(),
    }
}

/// What a paste sends: newlines as the Enter a terminal sends, inside the
/// brackets when the program asked for them.
pub(super) fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text.replace("\x1b[201~", "").replace("\r\n", "\r").replace('\n', "\r");
    match bracketed {
        true => format!("\x1b[200~{body}\x1b[201~").into_bytes(),
        false => body.into_bytes(),
    }
}
