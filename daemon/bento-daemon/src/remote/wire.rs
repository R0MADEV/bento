//! What travels between the daemon and its remote clients (the phone's web
//! page and the mobile app) about terminals, as types instead of loose JSON.
//! `mobile/contract/*.json` holds an example of each; the tests here and the
//! mobile app's tests both check against those same files, so a change on
//! either side that breaks the other fails a test instead of the phone.

use bento_core::activity::{Activity, Attention, Tone};
use bento_review::task_badges::TaskBadge;
use serde::{Deserialize, Serialize};

/// A terminal as the remote clients list it.
#[derive(Serialize)]
pub(super) struct TerminalSummary {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) cwd: String,
    pub(super) branch: Option<String>,
    pub(super) agent: Option<String>,
    pub(super) scope: Option<String>,
    /// Working, waiting or idle, and why it calls for the user, if it does
    /// (`bento_core::activity`): every client shows the same.
    pub(super) activity: Activity,
    pub(super) attention: Option<Attention>,
    /// How loud its chip is (`bento_core::activity::tone`).
    pub(super) tone: Tone,
}

/// A project of the Tasks panel (one of the repos shared with the app), with
/// its tasks.
#[derive(Serialize)]
pub(super) struct TaskProject {
    pub(super) repo: String,
    /// Its folder's name.
    pub(super) name: String,
    pub(super) tasks: Vec<TaskSummary>,
}

/// A task as its row shows it: the badges come worked out, by the rule every
/// client applies (`bento_review::task_badges`); the client only words them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TaskSummary {
    pub(super) path: String,
    pub(super) branch: Option<String>,
    pub(super) is_main: bool,
    /// Whether a container of its stack is running.
    pub(super) running: bool,
    pub(super) badges: Vec<TaskBadge>,
    /// The agents at work in it, to go straight into one (`task_agents`).
    pub(super) agents: Vec<crate::task_agents::TaskAgent>,
}

/// The answer to opening a terminal.
#[derive(Serialize)]
pub(super) struct Opened {
    pub(super) id: String,
}

/// A control message the daemon sends down a terminal's socket. Anything else
/// on it is the terminal's own output.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum FromDaemon {
    /// The terminal's one shared size: every client draws at it.
    Size { rows: u16, cols: u16 },
    Title { value: String },
    Exit,
}

impl FromDaemon {
    pub(super) fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// A control message a client sends up the socket. Any other text is typed
/// into the terminal.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum ToDaemon {
    Resize { rows: u16, cols: u16 },
}

impl ToDaemon {
    /// The control message `text` is, or None when it is something to type.
    pub(super) fn read(text: &str) -> Option<ToDaemon> {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn contract(name: &str) -> Value {
        let path = format!("{}/../../mobile/contract/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn the_terminal_list_has_the_contract_shape() {
        let listed = [
            TerminalSummary {
                id: "pty-1".into(),
                title: "zsh".into(),
                cwd: "/Users/ana/code/bento".into(),
                branch: Some("main".into()),
                agent: None,
                scope: None,
                activity: Activity::Idle,
                attention: None,
                tone: Tone::Quiet,
            },
            TerminalSummary {
                id: "pty-mobile-2".into(),
                title: "claude".into(),
                cwd: "/Users/ana/code/bento-task".into(),
                branch: Some("feat/login".into()),
                agent: Some("claude".into()),
                scope: Some("task:/Users/ana/code/bento-task".into()),
                activity: Activity::Waiting,
                attention: Some(Attention::Bell),
                tone: Tone::Calling,
            },
        ];
        assert_eq!(serde_json::to_value(listed).unwrap(), contract("terminals.json"));
    }

    #[test]
    fn the_task_list_has_the_contract_shape() {
        let main = TaskSummary {
            path: "/Users/ana/code/bento".into(),
            branch: Some("main".into()),
            is_main: true,
            running: false,
            badges: vec![TaskBadge::Clean],
            agents: vec![],
        };
        let login = TaskSummary {
            path: "/Users/ana/code/bento-login".into(),
            branch: Some("feat/login".into()),
            is_main: false,
            running: true,
            badges: vec![
                TaskBadge::AheadBehind { ahead: 2, behind: 1 },
                TaskBadge::Pr { state: "OPEN".into(), failed: 1, pending: 0, attention: true, headline: bento_review::task_badges::PrHeadline::Failed },
                TaskBadge::Rebase { current: Some(2), total: Some(5) },
                TaskBadge::Unpublished,
                TaskBadge::Backup,
                TaskBadge::Changes { count: 3 },
            ],
            agents: vec![crate::task_agents::TaskAgent {
                id: "pty-mobile-2".into(),
                agent: "claude".into(),
                activity: Activity::Waiting,
                attention: Some(Attention::Bell),
                tone: Tone::Calling,
            }],
        };
        let projects = [TaskProject { repo: "/Users/ana/code/bento".into(), name: "bento".into(), tasks: vec![main, login] }];
        assert_eq!(serde_json::to_value(projects).unwrap(), contract("tasks.json"));
    }

    #[test]
    fn an_agent_s_sessions_have_the_contract_shape() {
        let sessions = [
            bento_sessions::Session { agent: "claude".into(), id: "d20b7ada-88c8-4ee7-b4f1-78de4afbfe8c".into(), updated_at: 1_796_900_000_000 },
            bento_sessions::Session { agent: "codex".into(), id: "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b".into(), updated_at: 1_796_800_000_000 },
        ];
        assert_eq!(serde_json::to_value(sessions).unwrap(), contract("agent-sessions.json"));
    }

    #[test]
    fn an_opened_terminal_answers_with_its_id() {
        let opened = Opened { id: "pty-mobile-1a2b3c4d".into() };
        assert_eq!(serde_json::to_value(opened).unwrap(), contract("opened.json"));
    }

    #[test]
    fn the_socket_messages_have_the_contract_shape() {
        let socket = contract("socket.json");
        let from_daemon = [
            FromDaemon::Size { rows: 40, cols: 120 },
            FromDaemon::Title { value: "vim notes.md".into() },
            FromDaemon::Exit,
        ];
        assert_eq!(serde_json::to_value(from_daemon).unwrap(), socket["fromDaemon"]);
        let resize: Vec<ToDaemon> = serde_json::from_value(socket["toDaemon"].clone()).unwrap();
        assert_eq!(resize, [ToDaemon::Resize { rows: 30, cols: 90 }]);
    }

    #[test]
    fn text_that_is_no_control_message_is_typed_into_the_terminal() {
        assert_eq!(ToDaemon::read("ls -la\r"), None);
        assert_eq!(ToDaemon::read(r#"{"type":"other"}"#), None);
        assert_eq!(ToDaemon::read(r#"{"type":"resize","rows":30,"cols":90}"#), Some(ToDaemon::Resize { rows: 30, cols: 90 }));
    }

    /// The link shown to pair a phone: the app takes it apart again.
    #[test]
    fn the_pairing_link_has_the_contract_shape() {
        let example = contract("pairing.json");
        let (host, token) = (example["host"].as_str().unwrap(), example["token"].as_str().unwrap());
        let port = example["port"].as_u64().unwrap() as u16;
        assert_eq!(crate::remote::pairing_url(host, port, token), example["url"].as_str().unwrap());
    }
}
