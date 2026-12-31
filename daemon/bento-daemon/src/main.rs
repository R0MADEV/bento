//! bento-daemon — background process that owns terminals/agents and exposes
//! them over a localhost line-delimited JSON protocol. The CLI and the Tauri
//! app and the phone HTTP server all connect here.

mod agents;
mod agent_probe;
mod ipc;
mod pull_requests;
mod task_agents;
mod remote;
mod review_runs;
#[cfg(unix)]
mod upgrade;
mod worktree_port;

use bento_core::PtyManager;
use remote::RemoteControl;

/// When this daemon started: a binary modified after it is a newer build than
/// the code running, which `daemon.status` reports as `stale`.
static STARTED_AT: std::sync::LazyLock<std::time::SystemTime> =
    std::sync::LazyLock::new(std::time::SystemTime::now);

/// Keeps the computer from going to sleep on its own while the daemon runs:
/// asleep, the agents stop and the phone can no longer reach them. Putting it
/// to sleep by hand, or closing the lid, still works. `caffeinate -w` waits
/// for this process and ends with it, however it dies, so nothing is left
/// holding the machine awake.
#[cfg(target_os = "macos")]
fn stay_awake() {
    use std::process::{Command, Stdio};
    let spawned = Command::new("/usr/bin/caffeinate")
        .args(["-i", "-w", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(error) = spawned {
        eprintln!("bento-daemon: the computer may go to sleep (caffeinate: {error})");
    }
}

#[cfg(not(target_os = "macos"))]
fn stay_awake() {}

#[cfg(unix)]
fn took_over(manager: &PtyManager) -> bool {
    upgrade::take_over(manager)
}

#[cfg(not(unix))]
fn took_over(_manager: &PtyManager) -> bool {
    false
}

#[tokio::main]
async fn main() {
    std::sync::LazyLock::force(&STARTED_AT);
    let addr = bento_core::daemon_process::addr();
    let manager = PtyManager::new();
    let remote = RemoteControl::default();

    // Opt-in via env for the manual / test workflow:
    //   BENTO_REMOTE_ADDR=0.0.0.0:7879 BENTO_REMOTE_TOKEN=mytoken bento-daemon
    if let Ok(remote_addr) = std::env::var("BENTO_REMOTE_ADDR") {
        let port: u16 = remote_addr.split(':').next_back()
            .and_then(|p| p.parse().ok())
            .unwrap_or(7879);
        let token = std::env::var("BENTO_REMOTE_TOKEN").ok();
        match remote.start(manager.clone(), port, token, false).await {
            Ok(info) => eprintln!("bento-daemon phone token: {}", info.token),
            Err(e) => eprintln!("bento-daemon remote: {e}"),
        }
    }

    // Only once the address is ours: a second daemon that fails to bind must
    // not resume the agents the first one is already running.
    let listener = match ipc::bind(&addr).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("bento-daemon: {error}");
            std::process::exit(1);
        }
    };
    // An image that took over keeps the `caffeinate` of the one before: it
    // waits for this same process.
    if !took_over(&manager) {
        stay_awake();
    }
    agents::restore(&manager);
    agents::watch(manager.clone());
    ipc::shared::watch();
    ipc::activity::watch(manager.clone());
    pull_requests::watch();
    review_runs::restore(manager.clone());

    if let Err(error) = ipc::serve(listener, manager, remote).await {
        eprintln!("bento-daemon: {error}");
        std::process::exit(1);
    }
}
