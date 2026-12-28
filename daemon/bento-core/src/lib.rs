//! bento-core — pure PTY/agent management shared by the daemon, the CLI and
//! (later) the Tauri app. No Tauri dependencies: output is delivered over a
//! broadcast channel instead of window events.

pub mod activity;
pub mod atomic;
pub mod daemon_process;
pub mod folders;
pub mod editor;
pub mod locale;
mod flow;
mod modes;
mod output;
mod process_tree;
pub use process_tree::running_pids;
pub mod profiles;
pub mod scripts;
pub mod shared;
pub mod task_of;
pub mod task_repos;
pub mod wire;
pub mod gather;
mod pty;
mod screen_state;
mod shared_size;

pub use flow::FlowClient;
pub use shared_size::size_to_claim;
pub use pty::{belongs, task_scope, ForegroundProcess, OpenOptions, PtyEvent, PtyInfo, PtyManager};
#[cfg(unix)]
pub use pty::{keep_across_exec, set_cloexec, HandedTerminal, Handoff};

/// The user's home folder: `HOME`, or `USERPROFILE` on Windows, which has no
/// `HOME`. Everything the clients share lives under it.
pub fn home_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(std::path::PathBuf::from(home))
}
