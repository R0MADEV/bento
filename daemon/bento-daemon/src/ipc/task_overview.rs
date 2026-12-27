//! `tasks.overview`: a project's tasks with everything their rows show, in
//! one answer. The CLI used to put it together itself: the list, then one
//! request per task for its ahead/behind, then the containers.

use bento_docker::Container;
use bento_review::backup::BackupStatus;
use bento_review::rebase::RebaseStatus;
use bento_review::task_badges::{active_rebase, moved_backup, TaskFacts};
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
    /// The rebase stopped halfway in it, whole: what the desktop opens on.
    pub rebase: Option<RebaseStatus>,
    /// The backup its branch moved away from, whole: what the badge names.
    pub backup: Option<BackupStatus>,
}

impl TaskOverview {
    /// A task's row, with the facts its badges are worked out from. The pull
    /// request is the one last asked to GitHub (`pull_requests`), not asked here.
    pub(crate) fn new(task: Task, ahead: u32, behind: u32, running: bool) -> TaskOverview {
        let rebase = active_rebase(&task.path);
        let backup = moved_backup(&task.path);
        let facts = TaskFacts {
            changes: task.status.total,
            ahead,
            behind,
            upstream_state: task.upstream.state.clone(),
            upstream_behind: task.upstream.behind,
            pr: crate::pull_requests::of(&task.path),
            ..TaskFacts::default()
        }
        .with_states(rebase.as_ref(), backup.as_ref());
        TaskOverview { task, running, facts, agents: Vec::new(), rebase, backup }
    }
}

/// The tasks of the repo at `cwd`, given the containers docker has, counted
/// against `base` on origin (the repo's default branch when none is given).
pub(crate) fn overview(cwd: &str, containers: &[Container], base: Option<&str>) -> Vec<TaskOverview> {
    overview_from(cwd, base, || containers.to_vec())
}

/// How many tasks are put together at once.
const TASKS_AT_ONCE: usize = 8;

/// `overview`, asking docker (`containers`) on its own thread while git works:
/// `docker ps` alone takes about as long as all the git of a project. The base
/// is the repo's, so it is worked out once and not once per task, and the
/// tasks are put together side by side, in git's order.
pub(crate) fn overview_from(cwd: &str, base: Option<&str>, containers: impl FnOnce() -> Vec<Container> + Send) -> Vec<TaskOverview> {
    crate::pull_requests::follow(cwd);
    std::thread::scope(|scope| {
        let docker = scope.spawn(containers);
        let base = base.map(str::to_string).unwrap_or_else(|| bento_review::branches::default_branch(cwd));
        let mut overviews = rows_of(bento_review::tasks::list(cwd), &base);
        let containers = docker.join().unwrap_or_default();
        for row in &mut overviews {
            row.running = bento_docker::task_is_running(&row.task.path, &containers);
        }
        overviews
    })
}

fn rows_of(tasks: Vec<Task>, base: &str) -> Vec<TaskOverview> {
    let mut rows = Vec::new();
    for group in tasks.chunks(TASKS_AT_ONCE) {
        let built = std::thread::scope(|scope| {
            let mut running = Vec::new();
            for task in group {
                running.push(scope.spawn(move || {
                    // No origin/<base> to count against is no badge, as in the app.
                    let (ahead, behind) = bento_review::tasks::ahead_behind_of(&task.path, Some(base)).unwrap_or_default();
                    TaskOverview::new(task.clone(), ahead, behind, false)
                }));
            }
            let mut built = Vec::new();
            for handle in running {
                if let Ok(row) = handle.join() {
                    built.push(row);
                }
            }
            built
        });
        rows.extend(built);
    }
    rows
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

    /// Docker was asked first and git waited for it; it is asked alongside
    /// the tasks now, once, and still says which stacks run.
    #[test]
    fn the_containers_are_asked_once_alongside_the_tasks() {
        let root = repo("alongside");
        let folder = root.file_name().unwrap().to_string_lossy().to_string();
        let asked = std::sync::atomic::AtomicUsize::new(0);

        let tasks = overview_from(&root.to_string_lossy(), None, || {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            vec![Container { name: format!("{folder}-web-1"), state: "running".into(), ..Container::default() }]
        });

        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(tasks[0].running);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_task_comes_with_its_counts_and_whether_its_stack_runs() {
        let root = repo("running");
        let folder = root.file_name().unwrap().to_string_lossy().to_string();
        let containers = [Container { name: format!("{folder}-web-1"), state: "running".into(), ..Container::default() }];

        let tasks = overview(&root.to_string_lossy(), &containers, None);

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

        let tasks = overview(&root.to_string_lossy(), &[], None);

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

        let tasks = overview(&path, &[], None);

        let row = serde_json::to_value(&tasks[0]).expect("json");
        assert_eq!(row["facts"]["backupDiffers"], true);
        assert!(row["backup"]["short"].is_string(), "what the badge's tooltip names");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_task_without_a_backup_or_a_rebase_carries_neither() {
        let root = repo("plain");
        let row = serde_json::to_value(&overview(&root.to_string_lossy(), &[], None)[0]).expect("json");
        assert!(row["backup"].is_null());
        assert!(row["rebase"].is_null());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The desktop counts against the base its panel has chosen; without
    /// one, the repo's default branch, as the CLI and the phone do.
    #[test]
    fn it_counts_against_the_base_it_is_given() {
        let root = repo("base");
        let path = root.to_string_lossy().to_string();
        git(&root, &["branch", "other"]);
        git(&root, &["checkout", "-q", "other"]);
        git(&root, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "on other"]);
        git(&root, &["checkout", "-q", "main"]);
        git(&root, &["remote", "add", "origin", &path]);
        git(&root, &["fetch", "-q", "origin"]);

        let against_other = serde_json::to_value(&overview(&path, &[], Some("other"))[0]).expect("json");
        let against_default = serde_json::to_value(&overview(&path, &[], None)[0]).expect("json");

        assert_eq!(against_other["facts"]["behind"], 1);
        assert_eq!(against_default["facts"]["behind"], 0);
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
        let task_path = overview(&path, &[], None)[0].task.path.clone();
        crate::pull_requests::remember(&task_path, Some(pr));

        let tasks = overview(&path, &[], None);

        assert_eq!(serde_json::to_value(&tasks[0]).expect("json")["facts"]["pr"]["number"], 7);
        crate::pull_requests::remember(&task_path, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_task_without_containers_is_not_running() {
        let root = repo("idle");
        let tasks = overview(&root.to_string_lossy(), &[], None);
        assert!(!tasks[0].running);
        let _ = std::fs::remove_dir_all(&root);
    }
}
