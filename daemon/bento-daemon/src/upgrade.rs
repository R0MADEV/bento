//! Becoming a new build without closing the user's terminals: the daemon
//! writes down what it hands over (`bento_core::Handoff`), turns into the new
//! binary with `exec` —same process, so the shells and agents keep their
//! parent and their terminal— and the new image takes them back on start.

use std::path::{Path, PathBuf};


use bento_core::{Handoff, PtyManager};

/// The argument that names the handoff a new image takes over.
const TAKE_OVER: &str = "--take-over";

/// Hands every terminal over and becomes `binary`. Only comes back when that
/// failed, with why; the terminals then stay where they are.
pub(crate) fn become_binary(manager: &PtyManager, binary: &str) -> String {
    let handoff = manager.hand_off();
    let path = std::env::temp_dir().join(format!("bento-daemon-handoff-{}.json", std::process::id()));
    if let Err(error) = write_handoff(&path, &handoff) {
        return format!("could not write the handoff: {error}");
    }
    eprintln!("bento-daemon: becoming {binary} with {} terminal(s)", handoff.terminals.len());
    use std::os::unix::process::CommandExt;
    // Only returns when it failed.
    let error = std::process::Command::new(binary).arg(TAKE_OVER).arg(&path).exec();
    let _ = std::fs::remove_file(&path);
    format!("could not become {binary}: {error}")
}

/// Takes back the terminals the image before this one handed over, when it
/// was started to (`--take-over`). Whether it was.
pub(crate) fn take_over(manager: &PtyManager) -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = handoff_named(&args) else { return false };
    let Some(handoff) = read_handoff(&path) else {
        eprintln!("bento-daemon: no handoff at {}", path.display());
        return true;
    };
    let taken = manager.take_over(handoff);
    eprintln!("bento-daemon: took over {} terminal(s)", taken.len());
    true
}

fn handoff_named(args: &[String]) -> Option<PathBuf> {
    let at = args.iter().position(|arg| arg == TAKE_OVER)?;
    args.get(at + 1).map(PathBuf::from)
}

fn write_handoff(path: &Path, handoff: &Handoff) -> std::io::Result<()> {
    let text = serde_json::to_string(handoff)?;
    std::fs::write(path, text)
}

/// The handoff at `path`, removed as it is read: it names descriptors that
/// mean something only to the image it was written for.
fn read_handoff(path: &Path) -> Option<Handoff> {
    let text = std::fs::read_to_string(path).ok()?;
    let _ = std::fs::remove_file(path);
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_handoff_to_take_over_is_named_on_the_command_line() {
        let named = handoff_named(&args(&["bento-daemon", TAKE_OVER, "/tmp/handoff.json"]));
        assert_eq!(named, Some(PathBuf::from("/tmp/handoff.json")));
    }

    #[test]
    fn a_plain_start_takes_nothing_over() {
        assert_eq!(handoff_named(&args(&["bento-daemon"])), None);
        assert_eq!(handoff_named(&args(&["bento-daemon", TAKE_OVER])), None);
    }

    #[test]
    fn a_handoff_is_read_back_once() {
        let path = std::env::temp_dir().join(format!("bento-upgrade-test-{}.json", std::process::id()));
        let handoff = bento_core::Handoff {
            terminals: vec![bento_core::HandedTerminal {
                id: "pty-1".into(), fd: 9, pid: 42, title: "t".into(), cwd: "/r".into(),
                scope: None, rows: 24, cols: 80, scrollback: "hola".into(), modes: String::new(),
            }],
        };
        write_handoff(&path, &handoff).unwrap();
        assert_eq!(read_handoff(&path), Some(handoff));
        assert!(!path.exists(), "read once: a later start must not take the same terminals again");
        assert_eq!(read_handoff(&path), None);
    }
}
