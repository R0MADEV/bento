//! The reviews as Tasks lists the tasks: by project, the projects shared
//! with the app first and in their order, each with its reviews newest
//! first. Every row says what can be done to it and what touching it opens,
//! and the list carries its sums: the clients paint them, none decides.

use serde::Serialize;

use super::registry::{RunInfo, RunState};

/// What can be done to a review from its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Stop,
    Relaunch,
    Dismiss,
}

/// What touching its row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Opens {
    /// Its agent's terminal: it is at it, or waiting on the person.
    Terminal,
    /// Its report, or how far it got.
    Report,
}

/// One review in its group, with what its agent's terminal is doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Row {
    #[serde(flatten)]
    pub(crate) info: RunInfo,
    /// "working", "waiting" or "idle" while its terminal is open: whether
    /// the agent is at it or waiting for the person.
    pub(crate) activity: Option<String>,
    /// Queued or running.
    pub(crate) live: bool,
    pub(crate) actions: Vec<Action>,
    pub(crate) opens: Opens,
    /// The terminal to show when it opens there.
    pub(crate) focus_terminal: Option<String>,
    /// Its task's folder name, as Tasks shows it.
    pub(crate) folder: Option<String>,
    /// The agents asked for, one by one.
    pub(crate) agent_list: Vec<String>,
}

impl Row {
    pub(crate) fn of(info: RunInfo, activity: Option<String>) -> Row {
        let live = info.state.is_live();
        let has_its_agent = live || activity.is_some();
        let focus_terminal = info.terminals.first().cloned();
        let opens_terminal = has_its_agent && focus_terminal.is_some();
        let opens = if opens_terminal { Opens::Terminal } else { Opens::Report };
        let folder = info.task.as_deref().and_then(folder_of);
        let agent_list = super::terminal::agents_of(&info.agents);
        let actions = actions_of(info.state);
        Row { info, activity, live, actions, opens, focus_terminal, folder, agent_list }
    }
}

/// A live review can be stopped; an ended one taken off the list, and
/// launched again unless it finished well.
fn actions_of(state: RunState) -> Vec<Action> {
    if state.is_live() {
        return vec![Action::Stop];
    }
    if state == RunState::Done {
        return vec![Action::Dismiss];
    }
    vec![Action::Relaunch, Action::Dismiss]
}

fn folder_of(task: &str) -> Option<String> {
    let name = std::path::Path::new(task).file_name()?;
    Some(name.to_string_lossy().into_owned())
}

/// A project and its reviews.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Group {
    pub(crate) project: String,
    pub(crate) name: String,
    pub(crate) rows: Vec<Row>,
}

/// The bars at the foot of the list: finished of all, and those under way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) live: usize,
}

/// The whole list as every client paints it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Overview {
    pub(crate) groups: Vec<Group>,
    pub(crate) summary: Summary,
}

pub(crate) fn summary(groups: &[Group]) -> Summary {
    let mut summary = Summary::default();
    for group in groups {
        for row in &group.rows {
            summary.total += 1;
            if row.info.state == RunState::Done {
                summary.done += 1;
            }
            if row.live {
                summary.live += 1;
            }
        }
    }
    summary
}

fn group_of(project: &str) -> Group {
    Group { project: project.to_string(), name: bento_core::task_repos::project_name(project).to_string(), rows: Vec::new() }
}

fn index_of(groups: &[Group], project: &str) -> Option<usize> {
    for (index, group) in groups.iter().enumerate() {
        if group.project == project {
            return Some(index);
        }
    }
    None
}

/// `runs` (newest first) under their projects: every shared project, even
/// one without reviews, so a review can be launched in it; then any other
/// folder that was reviewed.
pub(crate) fn grouped(projects: &[String], runs: Vec<Row>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for project in projects {
        groups.push(group_of(project));
    }
    for row in runs {
        let index = match index_of(&groups, &row.info.cwd) {
            Some(index) => index,
            None => {
                groups.push(group_of(&row.info.cwd));
                groups.len() - 1
            }
        };
        groups[index].rows.push(row);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::registry::{Registry, Spec};

    fn spec(cwd: &str, branch: &str) -> Spec {
        Spec { cwd: cwd.to_string(), base: "main".into(), branch: Some(branch.to_string()), context: None, agents: "claude,codex".into(), in_terminal: true }
    }

    fn rows(cwds: &[&str]) -> Vec<Row> {
        let mut registry = Registry::default();
        for (index, cwd) in cwds.iter().enumerate() {
            registry.start(spec(cwd, &format!("b{index}")), format!("{index}"), index as u64);
        }
        let mut rows = Vec::new();
        for info in registry.list(None) {
            rows.push(Row::of(info, None));
        }
        rows
    }

    fn names(groups: &[Group]) -> Vec<(String, usize)> {
        let mut names = Vec::new();
        for group in groups {
            names.push((group.name.clone(), group.rows.len()));
        }
        names
    }

    fn info_in(state: RunState, terminals: &[&str]) -> RunInfo {
        let mut registry = Registry::default();
        registry.start(spec("/r/deitu", "feat/a"), "1".into(), 0);
        let mut info = registry.info("1").expect("started");
        info.state = state;
        info.task = Some("/r/deitu-tasks/feat-a".into());
        let mut opened = Vec::new();
        for terminal in terminals {
            opened.push(terminal.to_string());
        }
        info.terminals = opened;
        info
    }

    #[test]
    fn reviews_go_under_their_project_in_the_shared_order() {
        let projects = vec!["/r/deitu".to_string(), "/r/ivozprovider".to_string()];
        let groups = grouped(&projects, rows(&["/r/ivozprovider", "/r/deitu", "/r/ivozprovider"]));
        assert_eq!(names(&groups), [("deitu".to_string(), 1), ("ivozprovider".to_string(), 2)]);
    }

    #[test]
    fn a_shared_project_without_reviews_is_still_listed_to_launch_one() {
        let projects = vec!["/r/deitu".to_string(), "/r/aps".to_string()];
        let groups = grouped(&projects, rows(&["/r/deitu"]));
        assert_eq!(names(&groups), [("deitu".to_string(), 1), ("aps".to_string(), 0)]);
    }

    #[test]
    fn a_folder_reviewed_but_not_shared_comes_after_the_projects() {
        let projects = vec!["/r/deitu".to_string()];
        let groups = grouped(&projects, rows(&["/tmp/otro"]));
        assert_eq!(names(&groups), [("deitu".to_string(), 0), ("otro".to_string(), 1)]);
    }

    #[test]
    fn within_a_project_the_newest_review_is_first() {
        let projects = vec!["/r/deitu".to_string()];
        let groups = grouped(&projects, rows(&["/r/deitu", "/r/deitu"]));
        assert_eq!(groups[0].rows[0].info.id, "1");
    }

    #[test]
    fn what_a_row_allows_is_decided_by_its_state() {
        assert_eq!(Row::of(info_in(RunState::Running, &[]), None).actions, [Action::Stop]);
        assert_eq!(Row::of(info_in(RunState::Queued, &[]), None).actions, [Action::Stop]);
        assert_eq!(Row::of(info_in(RunState::Done, &[]), None).actions, [Action::Dismiss]);
        for ended in [RunState::Failed, RunState::Cancelled, RunState::Interrupted] {
            assert_eq!(Row::of(info_in(ended, &[]), None).actions, [Action::Relaunch, Action::Dismiss], "{ended:?}");
        }
    }

    #[test]
    fn a_row_opens_its_terminal_while_its_agent_is_there() {
        let running = Row::of(info_in(RunState::Running, &["pty-review-1-0", "pty-review-1-1"]), None);
        assert_eq!(running.opens, Opens::Terminal);
        assert_eq!(running.focus_terminal.as_deref(), Some("pty-review-1-0"));
        let waiting = Row::of(info_in(RunState::Done, &["pty-review-1-0"]), Some("waiting".into()));
        assert_eq!(waiting.opens, Opens::Terminal, "done, its agent still waits on the person");
        let closed = Row::of(info_in(RunState::Done, &["pty-review-1-0"]), None);
        assert_eq!(closed.opens, Opens::Report, "its terminal is gone");
        let background = Row::of(info_in(RunState::Running, &[]), None);
        assert_eq!(background.opens, Opens::Report, "not done in a terminal");
    }

    #[test]
    fn a_row_names_its_folder_and_its_agents() {
        let row = Row::of(info_in(RunState::Running, &[]), None);
        assert_eq!(row.folder.as_deref(), Some("feat-a"));
        assert_eq!(row.agent_list, ["claude", "codex"]);
        assert!(row.live);
    }

    #[test]
    fn the_summary_counts_finished_and_under_way_of_every_project() {
        let mut done = Row::of(info_in(RunState::Done, &[]), None);
        done.info.cwd = "/r/aps".into();
        let rows = vec![Row::of(info_in(RunState::Running, &[]), None), Row::of(info_in(RunState::Failed, &[]), None), done];
        let groups = grouped(&["/r/deitu".to_string()], rows);
        assert_eq!(summary(&groups), Summary { done: 1, total: 3, live: 1 });
    }

    #[test]
    fn a_row_is_sent_with_its_rules_as_plain_words() {
        let row = Row::of(info_in(RunState::Failed, &[]), None);
        let sent = serde_json::to_value(&row).expect("serializes");
        assert_eq!(sent["actions"], serde_json::json!(["relaunch", "dismiss"]));
        assert_eq!(sent["opens"], "report");
        assert_eq!(sent["live"], false);
        assert_eq!(sent["id"], "1", "the review's own fields are still at the top");
    }
}
