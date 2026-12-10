//! Jira for every Bento client: the accounts, the REST calls and what their
//! answers mean (issues, boards, transitions, details). The desktop, the CLI
//! and whatever comes next call this; they only paint what it returns.

pub mod account;
pub mod board;
pub mod choice;
pub mod bulk;
pub mod client;
pub mod detail;
pub mod issue;
pub mod relations;
pub mod transition;
pub mod urls;
pub mod wiki;
