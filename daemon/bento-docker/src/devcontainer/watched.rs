//! A long command watched for silence: a devcontainer that builds images may
//! take many minutes, but one that writes nothing for long is stuck (Docker
//! waiting on its credentials helper, say). It is stopped then, and the last
//! thing it said tells where.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// What a watched command said: its output, and the last lines of its log,
/// where a tool tells why it failed.
#[derive(Debug, PartialEq)]
pub struct Watched {
    pub output: String,
    pub log: Vec<String>,
}

/// How many of the log's last lines are kept.
const LOG_TAIL: usize = 40;

/// Runs `command`, its output answered; stopped when it says nothing on its
/// log (stderr) for `stall`.
pub fn run_watched(mut command: Command, stall: Duration) -> Result<Watched, String> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    own_group(&mut command);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or("no output")?;
    let stderr = child.stderr.take().ok_or("no log")?;
    let reading = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let (said, heard) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if said.send(line).is_err() {
                break;
            }
        }
    });
    let mut log: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    loop {
        match heard.recv_timeout(stall) {
            Ok(line) => {
                if log.len() == LOG_TAIL {
                    log.pop_front();
                }
                log.push_back(line);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                stop(&mut child);
                let last = log.back().cloned().unwrap_or_default();
                return Err(format!("{STALLED}: {last}"));
            }
        }
    }
    let _ = child.wait();
    let output = reading.join().map_err(|_| "output lost".to_string())?;
    Ok(Watched { output, log: log.into() })
}

/// The error a stopped command answers, before its last line.
pub const STALLED: &str = "devcontainer-stalled";

// Its own process group, so stopping it stops what it started too (a
// credentials helper Docker is waiting on).
#[cfg(unix)]
fn own_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(not(unix))]
fn own_group(_command: &mut Command) {}

#[cfg(unix)]
fn stop(child: &mut Child) {
    let group = format!("-{}", child.id());
    let _ = Command::new("kill").args(["-TERM", "--", &group]).status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(unix))]
fn stop(child: &mut Child) {
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_command_that_keeps_talking_answers_its_output() {
        let answer = run_watched(shell("echo working >&2; echo done"), Duration::from_secs(5)).unwrap();
        assert_eq!(answer.output, "done\n");
        assert_eq!(answer.log, ["working"], "the log too, for a failure to say why");
    }

    #[test]
    fn a_silent_command_is_stopped_saying_where_it_stopped() {
        let answer = run_watched(shell("echo resolving feature >&2; sleep 30"), Duration::from_millis(500));
        let error = answer.unwrap_err();
        assert!(error.contains("resolving feature"), "{error}");
    }
}
