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

/// Most lines handed over at once, so a flood still shows steadily.
pub const BATCH_LINES: usize = 500;

/// Hands over a batch line by line, for whoever takes them one at a time.
pub fn one_by_one(mut on_line: impl FnMut(LogLine) -> bool + Clone) -> impl FnMut(Vec<LogLine>) -> bool + Clone {
    move |lines| {
        for line in lines {
            if !on_line(line) {
                return false;
            }
        }
        true
    }
}

/// Follows a container's log from its last `tail` lines. `on_lines` gets
/// them, on threads of their own, the lines already waiting together, until it
/// answers false, the container stops or the [`Follow`] is dropped; when it
/// ends by itself, `on_lines` is dropped.
pub fn container(id: &str, tail: u32, on_lines: impl FnMut(Vec<LogLine>) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    if !is_safe_container(id) {
        return Err("contenedor inválido".into());
    }
    let mut command = Command::new(docker_bin().ok_or("docker no encontrado")?);
    command.args(["logs", "-f", "--tail", &tail.to_string(), id]);
    start(command, on_lines)
}

/// Follows the log of every service of a worktree's stack.
pub fn stack(worktree: &str, tail: u32, on_lines: impl FnMut(Vec<LogLine>) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    start(stack_command(worktree, tail, true)?, on_lines)
}

/// The last `tail` lines of every service of a worktree's stack, at once.
pub fn stack_logs(worktree: &str, tail: u32) -> Result<String, String> {
    let out = stack_command(worktree, tail, false)?.output().map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(text)
}

// `docker compose logs` of the worktree's own stack, as it runs.
fn stack_command(worktree: &str, tail: u32, follow: bool) -> Result<Command, String> {
    let mut command = Command::new(docker_bin().ok_or("docker no encontrado")?);
    command.args(stack_log_args(tail, follow)).current_dir(worktree);
    command.envs(crate::isolate::stack_env(worktree));
    Ok(command)
}

/// `compose logs` for the last `tail` lines, following them when `follow`.
pub fn stack_log_args(tail: u32, follow: bool) -> Vec<String> {
    let mut args = vec!["compose".to_string(), "logs".into(), "--tail".into(), tail.to_string()];
    if follow {
        args.push(FOLLOW.into());
    }
    args
}

const FOLLOW: &str = "-f";

/// Docker keeps what a container wrote to each stream apart, and both are its log.
fn start(mut command: Command, on_lines: impl FnMut(Vec<LogLine>) -> bool + Clone + Send + 'static) -> Result<Follow, String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(out) = child.stdout.take() {
        let on_lines = on_lines.clone();
        std::thread::spawn(move || read(out, on_lines));
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || read(err, on_lines));
    }
    Ok(Follow { child })
}

/// By bytes and not by text: a line that is not UTF-8 is shown as it can be,
/// and the log goes on. A batch is handed over as soon as nothing else is
/// waiting in the buffer, so batching never holds a line back.
fn read(stream: impl Read, mut on_lines: impl FnMut(Vec<LogLine>) -> bool) {
    let mut reader = BufReader::new(stream);
    let mut trail = ErrorTrail::default();
    let mut bytes = Vec::new();
    let mut batch = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_end_matches(['\n', '\r']).to_string();
        let is_error = trail.keeps(&text);
        batch.push(LogLine { text, is_error });
        let is_nothing_waiting = reader.buffer().is_empty();
        let is_full = batch.len() >= BATCH_LINES;
        if (is_nothing_waiting || is_full) && !on_lines(std::mem::take(&mut batch)) {
            return;
        }
    }
    if !batch.is_empty() {
        on_lines(batch);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stack_s_log_is_its_compose_log_followed_or_not() {
        assert_eq!(super::stack_log_args(500, false), ["compose", "logs", "--tail", "500"]);
        assert_eq!(super::stack_log_args(200, true), ["compose", "logs", "--tail", "200", "-f"]);
    }

    use super::*;

    fn lines_of(bytes: &[u8]) -> Vec<LogLine> {
        let mut seen = Vec::new();
        read(bytes, |lines| {
            seen.extend(lines);
            true
        });
        seen
    }

    fn batches_of(bytes: &[u8]) -> Vec<usize> {
        let mut sizes = Vec::new();
        read(bytes, |lines| {
            sizes.push(lines.len());
            true
        });
        sizes
    }

    /// Each line was its own event: a chatty container meant thousands of
    /// JavaScript evaluations a second in the app.
    #[test]
    fn lines_already_waiting_are_handed_over_together() {
        assert_eq!(batches_of(b"a\nb\nc\nd\n"), [4]);
    }

    #[test]
    fn a_flood_is_handed_over_in_bounded_batches() {
        let flood = "line\n".repeat(BATCH_LINES + 1);
        assert_eq!(batches_of(flood.as_bytes()), [BATCH_LINES, 1]);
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
        let flood = "line\n".repeat(BATCH_LINES * 3);
        let mut batches = 0;
        read(flood.as_bytes(), |_| {
            batches += 1;
            false
        });
        assert_eq!(batches, 1);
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
        let _follow = start(shell("echo out; echo err >&2"), one_by_one(move |line| tx.send(line.text).is_ok())).unwrap();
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
