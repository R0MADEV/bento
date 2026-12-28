//! The daemon's process lifecycle, shared by every client that may launch it
//! (the desktop app and the CLI) and by the daemon itself, which reports
//! whether it is running an outdated binary.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// The IPC protocol this build speaks. Bump it whenever a client starts
/// relying on something an older daemon lacks: the app then replaces a daemon
/// on another protocol (a CLI-started one from another build, say) instead of
/// talking past it. Daemons from before this existed count as protocol 1.
/// 2: flow control (`terminal.subscribe { flow }`, `terminal.ack`).
/// 3: `terminal.unsubscribe`, so a closed panel detaches without killing.
/// 4: `activity.subscribe`, so clients are told instead of asking.
pub const PROTOCOL: u32 = 4;

/// Where a detached daemon writes its output — the same file the launchd
/// service uses, so there is one place to look whoever started it.
pub const LOG_PATH: &str = "/tmp/bento-daemon.log";

/// Whether the binary on disk was rebuilt or replaced after the process that
/// runs it started — the running daemon is then old code and should be
/// restarted. An unreadable binary (deleted, moved) counts as replaced.
pub fn binary_replaced(binary_modified: Option<SystemTime>, started: SystemTime) -> bool {
    binary_modified.is_none_or(|modified| modified > started)
}

/// `binary_replaced` for the current process's own executable.
pub fn running_binary_replaced(started: SystemTime) -> bool {
    let modified = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|meta| meta.modified())
        .ok();
    binary_replaced(modified, started)
}

/// Launch the daemon so it outlives whoever launched it: its own session (no
/// SIGHUP when that terminal or app goes away) and no inherited stdio — a
/// daemon still writing to the pipe of an app that has quit panics on its
/// next log line.
pub fn spawn_detached(mut cmd: Command) -> std::io::Result<Child> {
    cmd.stdin(Stdio::null()).stdout(log_sink()).stderr(log_sink());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // setsid(), not process_group(0): a new process group still leaves the
        // child in our *session*, so closing the terminal that started it sends
        // it SIGHUP and the daemon dies minutes later, looking like a crash.
        // setsid() leaves the session too — and it gives the child its own
        // group as well, so asking for both would make setsid() fail with
        // EPERM for already being a group leader.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    cmd.spawn()
}

/// Where the daemon listens unless `BENTO_DAEMON_ADDR` says otherwise.
pub const DEFAULT_ADDR: &str = "127.0.0.1:7877";

/// The daemon's address, for the daemon and every client alike.
pub fn addr() -> String {
    std::env::var("BENTO_DAEMON_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.into())
}

/// The daemon's binary to launch: `BENTO_DAEMON_BIN` when set, else the
/// development build when running from the repo (the copy next to the app is
/// only refreshed on packaging, so it would bring back old code), else the
/// one next to this executable.
pub fn binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    binary_in(std::env::var("BENTO_DAEMON_BIN").ok().as_deref(), exe.parent()?)
}

/// `binary`, given the override and the executable's folder.
fn binary_in(explicit: Option<&str>, dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "bento-daemon.exe" } else { "bento-daemon" };
    if let Some(explicit) = explicit {
        let path = PathBuf::from(explicit);
        return path.exists().then_some(path);
    }
    if let Some(dev) = dev_binary(dir, name) {
        return Some(dev);
    }
    let beside = dir.join(name);
    beside.exists().then_some(beside)
}

/// `<repo>/src-tauri/target/<profile>/` → `<repo>/daemon/target/<profile>/`.
fn dev_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    let profile = dir.file_name()?.to_string_lossy().into_owned();
    let repo = dir.parent()?.parent()?.parent()?;
    let candidate = repo.join("daemon").join("target").join(profile).join(name);
    candidate.exists().then_some(candidate)
}

/// What a look at the daemon's port found.
#[derive(Debug, PartialEq)]
pub enum Probe {
    /// Nothing is listening.
    Absent,
    /// Something is listening but did not answer `daemon.status` in time.
    NoReply,
    /// Its `daemon.status`.
    Answered(Value),
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Reuse,
    /// Old, and able to hand its terminals over: it becomes the new binary
    /// in place (`daemon.upgrade`), and they stay open.
    Upgrade { pid: Option<u32> },
    Replace { pid: Option<u32> },
    Start,
}

/// Reuse a daemon that speaks this build's protocol on a current binary.
/// Replace one running a rebuilt binary, another protocol, or too old to say.
/// A daemon slow to answer is never replaced: it may be busy, and replacing
/// it would take the user's terminals with it.
pub fn decide(probe: &Probe) -> Action {
    let status = match probe {
        Probe::Absent => return Action::Start,
        Probe::NoReply => return Action::Reuse,
        Probe::Answered(status) => status,
    };
    let is_stale = status.get("stale").and_then(Value::as_bool).unwrap_or(true);
    let protocol = status.get("protocol").and_then(Value::as_u64);
    let speaks_our_protocol = protocol == Some(u64::from(PROTOCOL));
    if !is_stale && speaks_our_protocol {
        return Action::Reuse;
    }
    let pid = status.get("pid").and_then(Value::as_u64).and_then(|pid| u32::try_from(pid).ok());
    let can_hand_over = status.get("handoff").and_then(Value::as_bool).unwrap_or(false);
    if can_hand_over {
        return Action::Upgrade { pid };
    }
    Action::Replace { pid }
}

/// What asks the daemon to become `binary`, keeping its terminals.
pub fn upgrade_request(binary: &Path) -> String {
    let request = serde_json::json!({ "id": "upgrade", "cmd": "daemon.upgrade", "binary": binary.display().to_string() });
    format!("{request}\n")
}

/// How asking a daemon to become a new build went.
#[derive(Debug, PartialEq)]
enum Upgrade {
    /// It could not be asked: it may be replaced the old way.
    NotAsked,
    /// A current one answers there now.
    Done,
    /// It was asked and is not current yet. It holds the terminals, or is
    /// becoming the build that will: it is never stopped for being slow.
    Pending,
}

/// Asks the daemon on `addr` to become `binary` and waits until a current
/// one answers there.
async fn upgrade(addr: &str, binary: &Path) -> Upgrade {
    let Ok(mut stream) = TcpStream::connect(addr).await else { return Upgrade::NotAsked };
    if stream.write_all(upgrade_request(binary).as_bytes()).await.is_err() {
        return Upgrade::NotAsked;
    }
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if decide(&probe(addr).await) == Action::Reuse {
            return Upgrade::Done;
        }
    }
    Upgrade::Pending
}

/// How `ensure_running` left things.
#[derive(Debug, PartialEq)]
pub enum Running {
    /// A current daemon was already there.
    Reused,
    /// The old one became the new build, keeping its terminals.
    Upgraded,
    /// One was started (replacing an old one, if there was).
    Started,
    /// One was launched but is not answering yet.
    NotAnswering,
}

/// A current daemon on `addr`: the one there if it will do; an old one that
/// can hand its terminals over turned into `binary` in place; else a new one
/// launched with `spawn` (an old one asked to go first). Every client that
/// may launch the daemon goes through this, so all of them reuse and replace
/// alike.
pub async fn ensure_running(addr: &str, binary: Option<&Path>, spawn: impl FnOnce()) -> Running {
    match decide(&probe(addr).await) {
        Action::Reuse => return Running::Reused,
        Action::Upgrade { pid } => {
            let upgraded = match binary {
                Some(binary) => upgrade(addr, binary).await,
                None => Upgrade::NotAsked,
            };
            match upgraded {
                Upgrade::Done => return Running::Upgraded,
                // Stopping it now would end every terminal it is handing over.
                Upgrade::Pending => return Running::NotAnswering,
                Upgrade::NotAsked => stop(addr, pid).await,
            }
        }
        Action::Replace { pid } => stop(addr, pid).await,
        Action::Start => {}
    }
    spawn();
    if wait_until(addr, true).await {
        return Running::Started;
    }
    Running::NotAnswering
}

/// Ask the daemon on `addr` for its status, giving a busy one a few chances.
pub async fn probe(addr: &str) -> Probe {
    for _ in 0..3 {
        let Ok(mut stream) = TcpStream::connect(addr).await else { return Probe::Absent };
        let ask = async {
            stream.write_all(b"{\"id\":\"status\",\"cmd\":\"daemon.status\"}\n").await.ok()?;
            let line = BufReader::new(&mut stream).lines().next_line().await.ok()??;
            serde_json::from_str::<Value>(&line).ok()?.get("data").cloned()
        };
        if let Ok(Some(status)) = tokio::time::timeout(Duration::from_secs(2), ask).await {
            return Probe::Answered(status);
        }
    }
    Probe::NoReply
}

/// Ask the daemon to exit and wait for its port to free; kill that one process
/// if it will not go. Its terminals go with it: they are its child processes.
pub async fn stop(addr: &str, pid: Option<u32>) {
    if let Ok(mut stream) = TcpStream::connect(addr).await {
        let _ = stream.write_all(b"{\"id\":\"stop\",\"cmd\":\"daemon.shutdown\"}\n").await;
    }
    if wait_until(addr, false).await {
        return;
    }
    let Some(pid) = pid else {
        eprintln!("bento: the old daemon did not stop and did not say its pid");
        return;
    };
    kill_process(pid);
    wait_until(addr, false).await;
}

fn kill_process(pid: u32) {
    #[cfg(unix)]
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status();
}

/// Poll for up to four seconds until the daemon is answering (or has
/// stopped answering); reports whether it got there.
pub async fn wait_until(addr: &str, answering: bool) -> bool {
    for _ in 0..40 {
        if TcpStream::connect(addr).await.is_ok() == answering {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn log_sink() -> Stdio {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(LOG_PATH)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(body: serde_json::Value) -> Probe {
        Probe::Answered(body)
    }

    #[test]
    fn a_current_daemon_is_reused() {
        let probe = status(json!({ "stale": false, "protocol": PROTOCOL, "pid": 7 }));
        assert_eq!(decide(&probe), Action::Reuse);
    }

    #[test]
    fn a_daemon_running_a_rebuilt_binary_is_replaced() {
        let probe = status(json!({ "stale": true, "protocol": PROTOCOL, "pid": 7 }));
        assert_eq!(decide(&probe), Action::Replace { pid: Some(7) });
    }

    /// A daemon started from another build is not stale by its own binary,
    /// but it may not understand what this client sends.
    #[test]
    fn a_daemon_speaking_another_protocol_is_replaced() {
        let probe = status(json!({ "stale": false, "protocol": PROTOCOL - 1, "pid": 7 }));
        assert_eq!(decide(&probe), Action::Replace { pid: Some(7) });
    }

    /// Daemons from before `stale`/`protocol` existed cannot say, and they are old code.
    #[test]
    fn a_daemon_that_cannot_tell_is_replaced() {
        assert_eq!(decide(&status(json!({ "terminals": 2 }))), Action::Replace { pid: None });
    }

    /// One that can hand its terminals over is upgraded in place instead:
    /// replacing it would end them.
    #[test]
    fn an_old_daemon_that_can_hand_over_is_upgraded() {
        let stale = status(json!({ "stale": true, "protocol": PROTOCOL, "pid": 7, "handoff": true }));
        assert_eq!(decide(&stale), Action::Upgrade { pid: Some(7) });
        let other_protocol = status(json!({ "stale": false, "protocol": PROTOCOL - 1, "pid": 7, "handoff": true }));
        assert_eq!(decide(&other_protocol), Action::Upgrade { pid: Some(7) });
    }

    #[test]
    fn a_current_daemon_that_can_hand_over_is_still_reused() {
        let probe = status(json!({ "stale": false, "protocol": PROTOCOL, "pid": 7, "handoff": true }));
        assert_eq!(decide(&probe), Action::Reuse);
    }

    #[test]
    fn the_upgrade_names_the_binary_to_become() {
        let line = upgrade_request(Path::new("/Applications/bento.app/Contents/MacOS/bento-daemon"));
        let sent: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(sent, json!({ "id": "upgrade", "cmd": "daemon.upgrade", "binary": "/Applications/bento.app/Contents/MacOS/bento-daemon" }));
        assert!(line.ends_with('\n'));
    }

    /// Slow is not dead: a busy daemon holds the user's terminals.
    #[test]
    fn a_daemon_that_does_not_answer_in_time_is_left_alone() {
        assert_eq!(decide(&Probe::NoReply), Action::Reuse);
    }

    #[test]
    fn with_no_daemon_one_is_started() {
        assert_eq!(decide(&Probe::Absent), Action::Start);
    }

    /// Every client finds the daemon the same way, an explicit one first.
    #[test]
    fn the_daemon_named_in_the_environment_is_the_one_launched() {
        let explicit = std::env::temp_dir().join(format!("bento-daemon-explicit-{}", std::process::id()));
        std::fs::write(&explicit, "").unwrap();
        assert_eq!(binary_in(Some(explicit.to_string_lossy().as_ref()), Path::new("/nowhere/bin")), Some(explicit.clone()));
        assert_eq!(binary_in(Some("/no/such/daemon"), Path::new("/nowhere/bin")), None, "a wrong one is not found, nor anything else here");
        let _ = std::fs::remove_file(explicit);
    }

    const STARTED: SystemTime = SystemTime::UNIX_EPOCH;

    #[test]
    fn a_binary_rebuilt_after_the_start_is_replaced() {
        assert!(binary_replaced(Some(STARTED + Duration::from_secs(5)), STARTED));
    }

    #[test]
    fn a_binary_older_than_the_start_is_current() {
        let built_before = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        assert!(!binary_replaced(Some(STARTED), built_before));
    }

    #[test]
    fn an_unreadable_binary_is_replaced() {
        assert!(binary_replaced(None, STARTED));
    }

    /// A process outlives the terminal or app that started it only if it is
    /// in its own session; this is the difference the daemon was missing.
    #[cfg(unix)]
    #[test]
    fn the_spawned_process_leaves_our_session() {
        let mut sleep = Command::new("/bin/sleep");
        sleep.arg("5");
        let mut child = spawn_detached(sleep).expect("could not spawn");
        let pid = child.id() as i32;

        let ours = unsafe { libc::getsid(0) };
        let theirs = unsafe { libc::getsid(pid) };
        let _ = child.kill();
        let _ = child.wait();

        assert_ne!(theirs, -1, "the child is gone: its session could not be checked");
        assert_ne!(theirs, ours, "the child is still in our session and will die with it");
    }
}
