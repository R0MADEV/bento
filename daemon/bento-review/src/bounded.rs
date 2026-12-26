//! Running `git` and `gh` with a time limit: one waiting on the network or on
//! a prompt nobody will answer held a worker thread forever, and everything
//! queued behind it on the same connection —typing included— waited with it.

use std::process::{Command, Output};
use std::time::Duration;

use std::io::Read;
use std::process::Stdio;

/// How long `git` may take: local work is far quicker, and a push or a fetch
/// that has not finished by then is waiting on something that will not come.
pub const GIT_LIMIT: Duration = Duration::from_secs(120);
/// How long `gh` may take to answer GitHub.
pub const GH_LIMIT: Duration = Duration::from_secs(60);

/// `command.output()`, ended once `limit` has passed: the command is killed
/// and a `TimedOut` error says so.
pub fn output_within(mut command: Command, limit: Duration) -> std::io::Result<Output> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    // Read as it comes: a full pipe would otherwise stop the command forever.
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("timed out after {}s", limit.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() })
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_finishes_gives_its_output() {
        let mut command = Command::new("echo");
        command.arg("hola");
        let out = output_within(command, Duration::from_secs(5)).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hola");
    }

    #[test]
    fn a_command_past_its_time_is_ended_and_said_so() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        let error = output_within(command, Duration::from_millis(200)).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "it waited for the command anyway");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    }
}
