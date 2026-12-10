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
pub mod profiles;
pub mod scripts;
pub mod shared;
pub mod task_of;
pub mod task_repos;
mod pty;
mod screen_state;
mod shared_size;

pub use flow::FlowClient;
pub use shared_size::size_to_claim;
pub use pty::{belongs, task_scope, ForegroundProcess, OpenOptions, PtyEvent, PtyInfo, PtyManager};
