//! A log as it is written, for whoever shows it live: the app's panels and
//! the CLI. Each line comes with whether it is an error's, its trace
//! included, by the rule the finished log is filtered with (`log_filter`).

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};

use serde::Serialize;

use crate::log_filter::ErrorTrail;
use crate::{docker_bin, is_safe_container};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub text: String,
    pub is_error: bool,
}

/// A log being followed. Dropping it stops its `docker`, and reaps it.
pub struct Follow {
    child: Child,
}

impl Drop for Follow {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Follows a container's log from its last `tail` lines. `on_line` gets each
/// one, on threads of their own, until it answers false, the container stops
/// or the [`Follow`] is dropped; when it ends by itself, `on_line` is dropped.
pub fn container(id: &str, tail: u32, on_line: impl FnMut(LogLine) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    if !is_safe_container(id) {
        return Err("contenedor inválido".into());
    }
    let mut command = Command::new(docker_bin().ok_or("docker no encontrado")?);
    command.args(["logs", "-f", "--tail", &tail.to_string(), id]);
    start(command, on_line)
}

/// Follows the log of every service of a worktree's stack.
pub fn stack(worktree: &str, tail: u32, on_line: impl FnMut(LogLine) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    let mut command = Command::new(docker_bin().ok_or("docker no encontrado")?);
    command.args(["compose", "logs", "-f", "--tail", &tail.to_string()]).current_dir(worktree);
    start(command, on_line)
}

/// Docker keeps what a container wrote to each stream apart, and both are its log.
fn start(mut command: Command, on_line: impl FnMut(LogLine) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(out) = child.stdout.take() {
        let on_line = on_line.clone();
        std::thread::spawn(move || read(out, on_line));
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || read(err, on_line));
    }
    Ok(Follow { child })
}

/// By bytes and not by text: a line that is not UTF-8 is shown as it can be,
/// and the log goes on.
fn read(stream: impl Read, mut on_line: impl FnMut(LogLine) -> bool) {
    let mut reader = BufReader::new(stream);
    let mut trail = ErrorTrail::default();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_end_matches(['\n', '\r']).to_string();
        let is_error = trail.keeps(&text);
        if !on_line(LogLine { text, is_error }) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(bytes: &[u8]) -> Vec<LogLine> {
        let mut seen = Vec::new();
        read(bytes, |line| {
            seen.push(line);
            true
        });
        seen
    }

    fn line(text: &str, is_error: bool) -> LogLine {
        LogLine { text: text.into(), is_error }
    }

    #[test]
    fn each_line_says_whether_it_is_an_error_s_its_trace_included() {
        assert_eq!(
            lines_of(b"GET / 200\r\n[ERROR] boom\n    at main.rs:3\nready"),
            [line("GET / 200", false), line("[ERROR] boom", true), line("    at main.rs:3", true), line("ready", false)]
        );
    }

    /// One stray byte ended the whole log, with nothing to say so.
    #[test]
    fn a_line_that_is_not_text_does_not_end_the_log() {
        let seen = lines_of(b"before\n\xff\xfe\nafter\n");
        assert_eq!((seen.len(), seen[2].text.as_str()), (3, "after"));
    }

    #[test]
    fn it_stops_reading_when_nobody_wants_more() {
        let mut seen = 0;
        read(&b"a\nb\nc\n"[..], |_| {
            seen += 1;
            seen < 2
        });
        assert_eq!(seen, 2);
    }

    #[test]
    fn a_name_that_is_not_a_container_s_is_refused() {
        assert!(container("--help", 10, |_| true).is_err());
    }

    #[cfg(unix)]
    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[cfg(unix)]
    #[test]
    fn both_streams_are_followed_until_it_ends() {
        let (tx, rx) = std::sync::mpsc::channel();
        let _follow = start(shell("echo out; echo err >&2"), move |line| tx.send(line.text).is_ok()).unwrap();
        // Ends only once nobody is left to send: both readers are done.
        let mut seen: Vec<String> = rx.iter().collect();
        seen.sort();
        assert_eq!(seen, ["err", "out"]);
    }

    #[cfg(unix)]
    #[test]
    fn dropping_it_stops_the_process_and_leaves_no_zombie() {
        let follow = start(shell("sleep 30"), |_| true).unwrap();
        let pid = follow.child.id().to_string();
        drop(follow);
        // `kill -0` still finds a process nobody waited for.
        let found = Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().unwrap();
        assert!(!found.success());
    }
}
