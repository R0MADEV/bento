//! Review logic shared by the desktop app (`src-tauri`), the daemon's phone
//! remote and the `bento` CLI/TUI. Until now each of them carried its own
//! copy — the prompt existed twice, once in Rust and once in TypeScript
//! (`src/core/ai/techReview.ts`), and the two had already drifted.

mod gh_account;
pub mod agent_list;
pub mod agents;
pub mod author_context;
pub mod backup;
pub mod bounded;
pub mod branches;
pub mod changes;
pub mod file_filter;
pub mod file_tree;
pub mod checkpoints;
pub mod ci_turn;
pub mod commit;
pub mod conflicts;
pub mod diff;
pub mod diff_lines;
pub mod edit;
pub mod failover;
pub mod log;
pub mod engine;
pub mod grep;
pub mod head;
pub mod lexis;
pub mod reports;
pub mod secrets;
pub mod snapshot;
pub mod stream;
mod timestamp;
pub mod operations;
pub mod orphans;
pub mod pr;
pub mod pr_checks;
pub mod pr_comment;
pub mod pr_discussion;
pub mod pr_list;
pub mod project_settings;
pub mod devcontainer_env;
pub mod web_routes;
pub mod http_envs;
pub mod http_request;
pub mod http_collections;
pub mod openapi;
pub mod question;
pub mod plan;
pub mod prompt;
pub mod rebase;
pub mod rebase_plan;
pub mod rules;
pub mod report;
pub mod review_task;
pub mod worktree_origin;
pub mod recommend;
pub mod status;
pub mod store;
pub mod submodules;
#[cfg(test)]
pub mod test_support;

pub mod sync;
pub mod tasks;
pub mod task_state;
pub mod task_badges;
pub mod task_names;
pub mod vcs;
pub mod threads;
pub mod viewed;
pub mod worktree;
pub mod worktree_add;
pub mod worktrees;

pub use prompt::{build_review_prompt, build_synthesis_prompt, ReviewPromptFile, ReviewPromptInput};
