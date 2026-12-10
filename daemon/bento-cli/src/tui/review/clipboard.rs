//! Copy to the clipboard from the terminal.

/// What gets copied from the marked row.
#[derive(Clone, Copy)]
pub(super) enum Copy {
    Diff,
    Path,
}

/// Actually writes it. Goes to the output by hand rather than through ratatui:
/// it is an order to the emulator, not something to draw.
pub(in crate::tui) fn copy_to_clipboard(text: &str) -> bool {
    use std::io::Write;

    let mut out = std::io::stdout();
    out.write_all(clipboard_sequence(text).as_bytes()).is_ok() && out.flush().is_ok()
}

/// What to write to the terminal to put something on the clipboard.
/// A terminal program has no clipboard of its own: it asks the emulator for
/// one with an OSC 52, which also travels over SSH — `pbcopy` would only work
/// on the machine next to you.
fn clipboard_sequence(text: &str) -> String {
    format!("\u{1b}]52;c;{}\u{1b}\\", base64(text.as_bytes()))
}

/// Base64 without dependencies: it is twelve lines and is only needed for the
/// above.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let mut bits = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            bits |= u32::from(*b) << (16 - 8 * i);
        }
        for i in 0..4 {
            // Groups the chunk doesn't fill get the usual padding.
            let full = i <= chunk.len();
            out.push(match full {
                true => ALPHABET[(bits >> (18 - 6 * i)) as usize & 0b11_1111] as char,
                false => '=',
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_clipboard_goes_through_the_terminal_itself() {
        // A terminal has no clipboard: ask the emulator for one with an
        // OSC 52 sequence, which also travels over SSH — `pbcopy` would only
        // work on the machine next to you.
        let sequence = super::clipboard_sequence("hola");

        assert!(sequence.starts_with("\u{1b}]52;c;"), "{sequence:?}");
        assert!(sequence.ends_with("\u{1b}\\"), "{sequence:?}");
        assert!(sequence.contains("aG9sYQ=="), "el texto en base64: {sequence:?}");
    }
}
