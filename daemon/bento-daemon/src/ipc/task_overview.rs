//! `tasks.overview`: a project's tasks with everything their rows show, in
//! one answer. The CLI used to put it together itself: the list, then one
//! request per task for its ahead/behind, then the containers.

use bento_docker::Container;
use bento_review::task_badges::TaskFacts;
use bento_review::tasks::Task;

/// A task and what its row shows beyond the list: the facts its badges are
/// worked out from (with how far it is from its base on origin, 0/0 when there
/// is no such branch to count against, as in the app) and whether a container
/// of its stack is running.
#[derive(serde::Serialize)]
pub(crate) struct TaskOverview {
    #[serde(flatten)]
    pub task: Task,
    pub running: bool,
    /// What its badges are worked out from (`TaskOverview::new`).
    pub facts: TaskFacts,
    /// The agents at work in it (`task_agents::fill`).
    pub agents: Vec<crate::task_agents::TaskAgent>,
}

impl TaskOverview {
    /// A task's row, with the facts its badges are worked out from. The pull
    /// request is the one last asked to GitHub (`pull_requests`), not asked here.
    pub(crate) fn new(task: Task, ahead: u32, behind: u32, running: bool) -> TaskOverview {
        let facts = TaskFacts {
            changes: task.status.total,
            ahead,
            behind,
            upstream_state: task.upstream.state.clone(),
            upstream_behind: task.upstream.behind,
            pr: crate::pull_requests::of(&task.path),
            ..TaskFacts::default()
        }
        .with_worktree_state(&task.path);
        TaskOverview { task, running, facts, agents: Vec::new() }
    }
}

/// The tasks of the repo at `cwd`, given the containers docker has.
pub(crate) fn overview(cwd: &str, containers: &[Container]) -> Vec<TaskOverview> {
    crate::pull_requests::follow(cwd);
    bento_review::tasks::list(cwd)
        .into_iter()
        .map(|task| {
            // No origin/<base> to count against is no badge, as in the app.
            let (ahead, behind) = bento_review::tasks::ahead_behind_of(&task.path, None).unwrap_or_default();
            let running = bento_docker::task_is_running(&task.path, containers);
            TaskOverview::new(task, ahead, behind, running)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git").args(args).current_dir(dir).status().expect("git");
        assert!(status.success(), "git {args:?}");
    }

    fn repo(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("bento-overview-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "first"]);
        root
    }

    #[test]
    fn each_task_comes_with_its_counts_and_whether_its_stack_runs() {
        let root = repo("running");
        let folder = root.file_name().unwrap().to_string_lossy().to_string();
        let containers = [Container { name: format!("{folder}-web-1"), state: "running".into(), ..Container::default() }];

        let tasks = overview(&root.to_string_lossy(), &containers);

        assert_eq!(tasks.len(), 1);
        let row = serde_json::to_value(&tasks[0]).expect("json");
        assert_eq!(row["is_main"], true, "the task's own fields stay at the top level");
        assert_eq!((row["facts"]["ahead"].clone(), row["facts"]["behind"].clone()), (serde_json::json!(0), serde_json::json!(0)), "no origin: nothing to count");
        assert_eq!(row["running"], true);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What its badges are worked out from, put together here once: the CLI
    /// and the phone read it instead of each reading the task's fields.
    #[test]
    fn each_task_comes_with_the_facts_its_badges_are_worked_out_from() {
        let root = repo("facts");
        std::fs::write(root.join("new.txt"), "x").unwrap();

        let tasks = overview(&root.to_string_lossy(), &[]);

        let facts = &serde_json::to_value(&tasks[0]).expect("json")["facts"];
        assert_eq!(facts["changes"], 1);
        assert_eq!(facts["upstreamState"], tasks[0].task.upstream.state.as_str());
        assert_eq!(facts["behind"], 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A branch moved away from its last backup is a badge on every client,
    /// not only on the desktop that reads the backup itself.
    #[test]
    fn each_task_says_whether_its_backup_differs() {
        let root = repo("backup");
        let path = root.to_string_lossy().to_string();
        bento_review::backup::create_history_backup(&path).unwrap();
        git(&root, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "second"]);

        let tasks = overview(&path, &[]);

        assert_eq!(serde_json::to_value(&tasks[0]).expect("json")["facts"]["backupDiffers"], true);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The pull request is asked to GitHub once a minute in one place
    /// (`pull_requests`), and every client gets its badge from here.
    #[test]
    fn each_task_comes_with_the_pull_request_known_for_it() {
        let root = repo("pr");
        let path = root.to_string_lossy().to_string();
        let pr = bento_review::pr::PrStatus {
            state: "OPEN".into(),
            title: "Add login".into(),
            url: "https://github.com/o/r/pull/7".into(),
            number: 7,
            base_ref_name: None,
            is_draft: None,
            mergeable: None,
            review_decision: None,
            status_check_rollup: vec![],
            checks: Default::default(),
        };
        // As git names the task (the temp folder's real path, on macOS).
        let task_path = overview(&path, &[])[0].task.path.clone();
        crate::pull_requests::remember(&task_path, Some(pr));

        let tasks = overview(&path, &[]);

        assert_eq!(serde_json::to_value(&tasks[0]).expect("json")["facts"]["pr"]["number"], 7);
        crate::pull_requests::remember(&task_path, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_task_without_containers_is_not_running() {
        let root = repo("idle");
        let tasks = overview(&root.to_string_lossy(), &[]);
        assert!(!tasks[0].running);
        let _ = std::fs::remove_dir_all(&root);
    }
}
