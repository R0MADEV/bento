//! The agents at work in each task, with what they are doing, for every
//! client's task list: which task a terminal works on is the core's rule
//! (`bento_core::task_of::task_of`), what it is doing too (`bento_core::activity`).

use std::collections::HashMap;

use bento_core::activity::{Activity, Attention, Tone};
use serde::Serialize;

/// An agent at work in a task, to go straight into its terminal.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskAgent {
    pub id: String,
    pub agent: String,
    pub activity: Activity,
    pub attention: Option<Attention>,
    /// How loud its chip is (`bento_core::activity::tone`).
    pub tone: Tone,
}

/// A terminal running an agent, as the rule needs it.
pub(crate) struct Running {
    pub scope: Option<String>,
    pub cwd: String,
    pub agent: TaskAgent,
}

/// The agents of `running`, by the task of `tasks` each works on.
pub(crate) fn place(running: Vec<Running>, tasks: &[String]) -> HashMap<String, Vec<TaskAgent>> {
    let mut placed: HashMap<String, Vec<TaskAgent>> = HashMap::new();
    for terminal in running {
        let Some(task) = bento_core::task_of::task_of(terminal.scope.as_deref(), &terminal.cwd, tasks) else { continue };
        placed.entry(task.to_string()).or_default().push(terminal.agent);
    }
    placed
}

/// The terminals of `manager` running an agent the daemon recognises.
pub(crate) fn running(manager: &bento_core::PtyManager) -> Vec<Running> {
    let mut running = Vec::new();
    for info in manager.list() {
        let Some(record) = crate::agents::of(&info.id) else { continue };
        let (activity, attention) = manager.activity(&info.id).unwrap_or((Activity::Idle, None));
        let cwd = record.cwd.unwrap_or(info.cwd);
        let tone = bento_core::activity::tone(activity, attention);
        let agent = TaskAgent { id: info.id, agent: record.agent, activity, attention, tone };
        running.push(Running { scope: info.scope, cwd, agent });
    }
    running
}

/// Gives each task of `rows` the agents at work in it.
pub(crate) fn fill(rows: &mut [crate::ipc::task_overview::TaskOverview], manager: &bento_core::PtyManager) {
    let tasks: Vec<String> = rows.iter().map(|row| row.task.path.clone()).collect();
    let mut placed = place(running(manager), &tasks);
    for row in rows {
        row.agents = placed.remove(&row.task.path).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(id: &str, scope: Option<&str>, cwd: &str) -> Running {
        let agent = TaskAgent { id: id.into(), agent: "claude".into(), activity: Activity::Working, attention: None, tone: Tone::Working };
        Running { scope: scope.map(String::from), cwd: cwd.into(), agent }
    }

    #[test]
    fn each_agent_goes_with_the_task_it_works_on() {
        let tasks = ["/r/bento", "/r/bento-login"].map(String::from).to_vec();
        let placed = place(
            vec![running("pty-1", None, "/r/bento-login/src"), running("pty-2", Some("task:/r/bento"), "/elsewhere"), running("pty-3", None, "/home")],
            &tasks,
        );

        assert_eq!(placed["/r/bento-login"].iter().map(|agent| agent.id.as_str()).collect::<Vec<_>>(), ["pty-1"]);
        assert_eq!(placed["/r/bento"].iter().map(|agent| agent.id.as_str()).collect::<Vec<_>>(), ["pty-2"]);
        assert_eq!(placed.len(), 2, "an agent outside every task goes with none");
    }
}
