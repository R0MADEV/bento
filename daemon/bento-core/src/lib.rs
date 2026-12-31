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
pub mod worktree_names;
pub mod gather;
pub mod listening;
pub mod local_files;
pub mod local_host;
pub mod web_url;
pub mod web_sessions;
pub mod fnv;
mod pty;
mod screen_state;
mod shared_size;

pub use flow::FlowClient;
pub use shared_size::size_to_claim;
pub use pty::{belongs, size_client, task_scope, ForegroundProcess, OpenOptions, PtyEvent, PtyInfo, PtyManager};
#[cfg(unix)]
pub use pty::{keep_across_exec, set_cloexec, HandedTerminal, Handoff};

/// The user's home folder: `HOME`, or `USERPROFILE` on Windows, which has no
/// `HOME`. Everything the clients share lives under it.
pub fn home_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(std::path::PathBuf::from(home))
}

/// Bento's own folder in the user's home (`~/.bento`): its plans, ledgers
/// and settings, never inside a project.
pub fn bento_home() -> Option<std::path::PathBuf> {
    Some(home_dir()?.join(BENTO_FOLDER))
}

/// Where the agents of the task at `path` keep their history, in every client.
pub fn task_agents_scope(path: &str) -> String {
    format!("{TASK_AGENTS_PREFIX}{path}")
}

const TASK_AGENTS_PREFIX: &str = "bento.agents.wt:";

/// Bento's folder, in the home and in a checkout.
pub const BENTO_FOLDER: &str = ".bento";
/// What a planned port is offered to a compose as (`BENTO_HOST_<container>`).
pub const HOST_PORT_PREFIX: &str = "BENTO_HOST_";

/// Bento's config folder (`~/.config/bento`: accounts, notes, scrollback,
/// the vault), made if missing.
pub fn bento_config_dir() -> Result<std::path::PathBuf, String> {
    let dir = home_dir().ok_or("no home dir")?.join(CONFIG_FOLDER).join(CONFIG_NAME);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

const CONFIG_FOLDER: &str = ".config";
const CONFIG_NAME: &str = "bento";
