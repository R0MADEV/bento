//! The reviews as Tasks lists the tasks: by project, the projects shared
//! with the app first and in their order, each with its reviews newest
//! first. Every client paints this as it comes, so the grouping is decided
//! once, here.

use serde::Serialize;

use super::registry::RunInfo;

/// One review in its group, with what its agent's terminal is doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Row {
    #[serde(flatten)]
    pub(crate) info: RunInfo,
    /// "working", "waiting" or "idle" while its terminal is open: whether
    /// the agent is at it or waiting for the person.
    pub(crate) activity: Option<String>,
}

/// A project and its reviews.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Group {
    pub(crate) project: String,
    pub(crate) name: String,
    pub(crate) rows: Vec<Row>,
}

fn group_of(project: &str) -> Group {
    Group { project: project.to_string(), name: bento_core::task_repos::project_name(project).to_string(), rows: Vec::new() }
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
        let mut at = None;
        for (index, group) in groups.iter().enumerate() {
            if group.project == row.info.cwd {
                at = Some(index);
            }
        }
        let index = match at {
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

    fn rows(cwds: &[&str]) -> Vec<Row> {
        let mut registry = Registry::default();
        for (index, cwd) in cwds.iter().enumerate() {
            let spec = Spec { cwd: cwd.to_string(), base: "main".into(), branch: Some(format!("b{index}")), context: None, agents: "claude".into(), in_terminal: true };
            registry.start(spec, format!("{index}"), index as u64);
        }
        let mut rows = Vec::new();
        for info in registry.list(None) {
            rows.push(Row { info, activity: None });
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
}
