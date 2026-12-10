//! A note edited in the user's own editor, in this terminal: the app edits
//! it in place, and a terminal's place for long text is `$VISUAL`/`$EDITOR`.
//! The screen is handed over while it runs and taken back after.

use std::path::{Path, PathBuf};

use crossterm::event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, EventStream};
use crossterm::execute;
use crate::i18n::tf;

/// Where a note is edited: a file of its own name, apart from the notes, so
/// the daemon stays the one that writes them.
pub(super) fn scratch_file(name: &str) -> PathBuf {
    let mut safe = String::new();
    for c in name.chars() {
        let is_safe = c == '.' || c.is_alphanumeric();
        safe.push(if is_safe { c } else { '_' });
    }
    std::env::temp_dir().join(format!("bento-note-{safe}"))
}

/// Runs the editor on `file` and takes the screen back. The keyboard reader
/// is dropped first: its thread would read the keys meant for the editor.
pub(super) async fn run(terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream, file: &Path) -> std::io::Result<Result<(), String>> {
    *events = EventStream::new();
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::try_restore()?;
    let (program, args) = bento_core::editor::in_terminal(std::env::var("VISUAL").ok(), std::env::var("EDITOR").ok());
    let mut editor = std::process::Command::new(&program);
    editor.args(args).arg(file);
    let status = tokio::task::spawn_blocking(move || editor.status()).await.map_err(std::io::Error::other)?;
    crossterm::terminal::enable_raw_mode()?;
    execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen, EnableMouseCapture, EnableBracketedPaste)?;
    // Blank, with both of ratatui's buffers blank too, so the next frame
    // paints every cell. `Terminal::clear` would ask the terminal where its
    // cursor is, and fail on one that does not answer.
    execute!(std::io::stdout(), crossterm::terminal::Clear(crossterm::terminal::ClearType::All))?;
    terminal.swap_buffers();
    terminal.swap_buffers();
    Ok(match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(tf("{program} terminó con {status}", &[("program", &program), ("status", &status)])),
        Err(error) => Err(tf("No se pudo abrir {program}: {error}", &[("program", &program), ("error", &error)])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_edited_in_a_file_of_its_own_name_in_the_temp_dir() {
        let file = scratch_file("mr8dg9qf.md");
        assert!(file.starts_with(std::env::temp_dir()));
        assert!(file.to_string_lossy().ends_with("bento-note-mr8dg9qf.md"));
        assert!(scratch_file("../x.md").to_string_lossy().ends_with("bento-note-.._x.md"), "no way out of the temp dir");
    }
}
