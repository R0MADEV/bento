//! `tasks.overview`: a project's tasks with everything their rows show, in
//! one answer. The CLI used to put it together itself: the list, then one
//! request per task for its ahead/behind, then the containers.

use bento_docker::Container;
use bento_review::tasks::Task;

/// A task and the facts its row shows beyond the list: how far it is from
/// its base on origin (0/0 when there is no such branch to count against, as
/// in the app) and whether a container of its stack is running.
#[derive(serde::Serialize)]
pub(super) struct TaskOverview {
    #[serde(flatten)]
    pub task: Task,
    pub ahead: u32,
    pub behind: u32,
    pub running: bool,
}

/// The tasks of the repo at `cwd`, given the containers docker has.
pub(super) fn overview(cwd: &str, containers: &[Container]) -> Vec<TaskOverview> {
    bento_review::tasks::list(cwd)
        .into_iter()
        .map(|task| {
            // No origin/<base> to count against is no badge, as in the app.
            let (ahead, behind) = bento_review::tasks::ahead_behind_of(&task.path, None).unwrap_or_default();
            let running = bento_docker::task_is_running(&task.path, containers);
            TaskOverview { task, ahead, behind, running }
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
        assert_eq!((row["ahead"].clone(), row["behind"].clone()), (serde_json::json!(0), serde_json::json!(0)), "no origin: nothing to count");
        assert_eq!(row["running"], true);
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
