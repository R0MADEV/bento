//! Tasks: each one is a worktree with its branch, what it has uncommitted
//! and how far it has drifted from its upstream. Plus the four operations done
//! on them — create, delete, commit and sync.
//!
//! It's the desktop task panel's logic, with no UI at all, so the CLI can
//! do the same without reimplementing it.

use serde::Serialize;

use crate::vcs::{current_branch, git_cmd, is_safe_branch};
use crate::worktrees::{self, WorktreeInfo};

/// What a worktree has uncommitted.
#[derive(Debug, Default, Clone, Serialize)]
pub struct TaskStatus {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub total: u32,
}

/// How far the branch has drifted from its upstream, and in which direction.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Upstream {
    pub name: Option<String>,
    pub state: String,
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub path: String,
    pub branch: Option<String>,
    pub head: String,
    /// The repo's own folder (`WorktreeInfo::is_main`).
    pub is_main: bool,
    pub status: TaskStatus,
    pub upstream: Upstream,
}

/// Counts the changes in `git status --porcelain`. A file that is both in the
/// index and modified counts in both columns: it's one file, but two
/// things to do with it.
pub fn parse_status(raw: &str) -> TaskStatus {
    let mut status = TaskStatus::default();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        status.total += 1;
        let bytes = line.as_bytes();
        let x = bytes.first().copied().unwrap_or(b' ');
        let y = bytes.get(1).copied().unwrap_or(b' ');
        if x == b'?' && y == b'?' {
            status.untracked += 1;
            continue;
        }
        if x != b' ' {
            status.staged += 1;
        }
        if y != b' ' {
            status.unstaged += 1;
        }
    }
    status
}

/// Commits the task at `cwd` has that its base on origin does not, and the
/// other way round: the row's ↑/↓. The base defaults to the repo's own. An
/// error when origin has no such branch to count against.
pub fn ahead_behind_of(cwd: &str, base: Option<&str>) -> Result<(u32, u32), String> {
    let base = base.map(str::to_string).unwrap_or_else(|| crate::branches::default_branch(cwd));
    let raw = crate::sync::ahead_behind(cwd, &base)?;
    Ok(parse_ahead_behind(&raw))
}

/// `rev-list --left-right --count @{u}...HEAD` prints "behind<TAB>ahead".
pub fn parse_ahead_behind(raw: &str) -> (u32, u32) {
    let mut parts = raw.split_whitespace();
    let behind = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let ahead = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    (ahead, behind)
}

/// The name of what you have to do: publish, pull, or sort out both.
pub fn sync_state(ahead: u32, behind: u32) -> &'static str {
    match (ahead, behind) {
        (0, 0) => "synced",
        (_, 0) => "ahead",
        (0, _) => "behind",
        _ => "diverged",
    }
}

fn check_message(message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("el mensaje del commit no puede estar vacío".into());
    }
    Ok(())
}

/// A task's name ends up as a branch and a folder, so the same rules as for a
/// branch apply: no flags and no escaping the directory.
fn check_task_name(name: &str) -> Result<(), String> {
    if !is_safe_branch(name) {
        return Err(format!("nombre de tarea inválido: {name}"));
    }
    Ok(())
}

pub fn upstream_of(cwd: &str) -> Upstream {
    let Ok(name) = git_cmd(cwd, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]) else {
        return Upstream { name: None, state: "unpublished".into(), ahead: 0, behind: 0 };
    };
    let counts = git_cmd(cwd, &["rev-list", "--left-right", "--count", "@{u}...HEAD"]).unwrap_or_default();
    let (ahead, behind) = parse_ahead_behind(&counts);
    Upstream { name: Some(name.trim().to_string()), state: sync_state(ahead, behind).into(), ahead, behind }
}

/// How many tasks are read at once.
const TASKS_AT_ONCE: usize = 8;

/// The repo's tasks, each with what it has pending: one git per task
/// (`task_state`), the tasks read side by side, in git's order.
pub fn list(cwd: &str) -> Vec<Task> {
    let worktrees = worktrees::tasks(cwd);
    let mut tasks = Vec::new();
    for group in worktrees.chunks(TASKS_AT_ONCE) {
        let states = std::thread::scope(|scope| {
            let mut running = Vec::new();
            for worktree in group {
                running.push(scope.spawn(move || crate::task_state::task_state(&worktree.path)));
            }
            let mut states = Vec::new();
            for handle in running {
                states.push(handle.join().unwrap_or_default());
            }
            states
        });
        let mut states = states.into_iter();
        for worktree in group {
            let (status, upstream) = states.next().unwrap_or_default();
            let WorktreeInfo { path, branch, head, is_main, .. } = worktree.clone();
            tasks.push(Task { status, upstream, path, branch, head, is_main });
        }
    }
    tasks
}

/// Creates a task: a new branch from `base` in its own worktree, named after
/// the branch in the repo's worktrees folder. Returns where it ended up.
pub fn create(repo: &str, name: &str, base: &str) -> Result<String, String> {
    check_task_name(name)?;
    let path_text = bento_core::worktree_names::folder(repo, name);
    create_at(repo, &path_text, name, base)?;
    Ok(path_text)
}

/// A repository with no commit yet: there is nothing to branch a task off.
pub const NO_COMMITS: &str = "el repositorio aún no tiene ningún commit";
/// The base branch asked for is not in the repository.
pub const NO_BASE: &str = "no existe la rama base";

/// Creates a task at a specific path: the panel's, chosen by whoever
/// creates it instead of derived from the name.
pub fn create_at(repo: &str, path: &str, branch: &str, base: &str) -> Result<(), String> {
    if !crate::branches::is_git_repo(repo) {
        return Err("not a git repository".into());
    }
    check_task_name(branch)?;
    if !is_safe_branch(base) {
        return Err(format!("rama base inválida: {base}"));
    }
    if std::path::Path::new(path).exists() {
        return Err(format!("ya existe {path}"));
    }
    if git_cmd(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        return Err(NO_COMMITS.into());
    }
    let base_commit = format!("{base}^{{commit}}");
    if git_cmd(repo, &["rev-parse", "--verify", "--quiet", &base_commit]).is_err() {
        return Err(format!("{NO_BASE}: {base}"));
    }
    git_cmd(repo, &["worktree", "add", path, "-b", branch, base])?;
    crate::submodules::bring(repo, path);
    // What git does not carry: the main checkout's local configs and
    // installed dependencies (`bento_core::local_files`).
    bento_core::local_files::bring(path);
    // The project's rules for its agents (`crate::rules`): a task is made
    // even when they cannot be written.
    let _ = crate::rules::apply(repo, std::path::Path::new(path), crate::rules::Kind::Task);
    Ok(())
}

/// Removes a task. Without `force` git refuses if there's unsaved work, which
/// is exactly what we want: there's no undo here.
///
/// If the `.git` inside the worktree is broken or gone, git says "not a
/// working tree" and stops: then the link is repaired and retried, or
/// the folder stays there forever.
pub fn remove(repo: &str, path: &str, force: bool) -> Result<(), String> {
    let attempt = |force: bool| {
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push(path);
        git_cmd(repo, &args).map(|_| ())
    };
    match attempt(force) {
        Err(e) if is_broken_link(&e) => {
            let _ = git_cmd(repo, &["worktree", "repair", path]);
            attempt(true)
        }
        // Git refuses any worktree holding submodules, clean or not: one
        // with nothing unsaved, its submodules' work included, goes anyway.
        Err(e) if e.contains(HOLDS_SUBMODULES) && is_clean_with_submodules(path) => attempt(true),
        result => result,
    }
}

const HOLDS_SUBMODULES: &str = "containing submodules";

// Nothing unsaved in the worktree at `path`, nor in its submodules.
fn is_clean_with_submodules(path: &str) -> bool {
    let Ok(status) = git_cmd(path, &["status", "--porcelain", "--ignore-submodules=none"]) else { return false };
    if !status.trim().is_empty() {
        return false;
    }
    let Ok(inside) = git_cmd(path, &["submodule", "foreach", "--quiet", "--recursive", "git status --porcelain"]) else { return false };
    inside.trim().is_empty()
}

/// Git refuses for two very different reasons: the worktree's link is
/// broken, or there's unsaved work. Only the first is repaired and
/// retried; the second is the protection we want to keep.
fn is_broken_link(error: &str) -> bool {
    error.contains("not a working tree") || error.contains("validation failed")
}

/// The repo's worktrees folder goes with its last worktree: `remove_dir`
/// only takes an empty folder, so one still holding another stays.
fn remove_empty_holder(path: &str) {
    let Some(holder) = std::path::Path::new(path).parent() else { return };
    let name = bento_core::worktree_names::name_of(holder);
    if !name.ends_with(bento_core::worktree_names::WORKTREES_SUFFIX) {
        return;
    }
    let _ = std::fs::remove_dir(holder);
}

/// Why the task at `path` can't be deleted without `force`, if it can't: it
/// has uncommitted work, which git would refuse to remove anyway. Asked
/// first, so nothing else (its stack) is stopped for a deletion refused.
pub fn refused_without_force(path: &str, force: bool) -> Option<String> {
    if force {
        return None;
    }
    let (status, _) = crate::task_state::task_state(path);
    if status.total == 0 {
        return None;
    }
    Some(format!("la tarea tiene {} cambio(s) sin guardar: bórrala forzando para perderlos", status.total))
}

/// Deletes a task as every client does: refused with unsaved changes unless
/// `force`, its stack taken away with its own data and images
/// (`compose::remove_task_stack`), the worktree gone (its branch stays as it
/// is) and Bento's plan for it dropped.
pub fn delete_task(repo: &str, path: &str, force: bool) -> Result<(), String> {
    if let Some(refused) = refused_without_force(path, force) {
        return Err(refused);
    }
    let _ = bento_docker::compose::remove_task_stack(path);
    delete(repo, path, force)?;
    bento_docker::stack_files::forget(path);
    Ok(())
}

/// Deletes the worktree at `path`, only it: its branch, with whatever it
/// holds, stays as it is.
pub fn delete(repo: &str, path: &str, force: bool) -> Result<(), String> {
    // Read while the folder is still there; a task made in it later starts clean.
    let filed_under = crate::operations::task_of(path);
    remove(repo, path, force)?;
    remove_empty_holder(path);
    let _ = crate::operations::clear(&filed_under);
    Ok(())
}

/// Commits everything in the task.
pub fn commit(cwd: &str, message: &str, amend: bool) -> Result<(), String> {
    check_message(message)?;
    git_cmd(cwd, &["add", "-A"])?;
    let mut args = vec!["commit", "-m", message];
    if amend {
        args.push("--amend");
    }
    git_cmd(cwd, &args).map(|_| ())
}

/// Pulls the upstream and puts yours on top. Rebase, not merge: a task's
/// branch is for a PR, and there a merge back only adds noise.
pub fn sync(cwd: &str) -> Result<String, String> {
    git_cmd(cwd, &["fetch", "--prune"])?;
    git_cmd(cwd, &["rebase", "--autostash", "@{u}"])
}

/// Publishes the branch. `--force-with-lease` never overwrites what you haven't seen.
/// The first time it's published under the branch name, not HEAD, so the
/// upstream ends up pointing at something with a name.
pub fn push(cwd: &str, force: bool) -> Result<String, String> {
    let branch = current_branch(cwd).map_err(|_| "cannot push: detached HEAD".to_string())?;
    let mut args = vec!["push"];
    if upstream_of(cwd).name.is_none() {
        args.extend(["--set-upstream", "origin", &branch]);
    } else if force {
        args.push("--force-with-lease");
    }
    git_cmd(cwd, &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ivozproviderFull: a repository with no commit yet answered git's
    /// "invalid reference: master", which said nothing of why.
    #[test]
    fn a_task_of_a_repository_without_commits_says_so() {
        let repo = crate::test_support::repo("no-commits");
        let root = repo.0.to_str().unwrap();
        let path = repo.0.with_file_name(format!("{}-task", repo.0.file_name().unwrap().to_string_lossy()));
        let error = create_at(root, path.to_str().unwrap(), "feat/x", "master").unwrap_err();
        assert_eq!(error, NO_COMMITS);
        crate::test_support::commit_file(&repo.0, "base\n", "base");
        let error = create_at(root, path.to_str().unwrap(), "feat/x", "nope").unwrap_err();
        assert_eq!(error, format!("{NO_BASE}: nope"));
    }

    /// Each task's state was asked one task after the other; they are asked
    /// side by side now, and still come in git's order with their own state.
    #[test]
    fn every_task_comes_in_git_s_order_with_its_own_changes() {
        let repo = crate::test_support::repo("tasks-order");
        crate::test_support::commit_file(&repo.0, "base\n", "base");
        let mut paths = vec![repo.0.clone()];
        for index in 1..=5 {
            let path = repo.0.with_file_name(format!("{}-t{index}", repo.0.file_name().unwrap().to_string_lossy()));
            crate::test_support::run(&repo.0, &["worktree", "add", "-q", "-b", &format!("t{index}"), path.to_str().unwrap()]);
            for file in 0..index {
                std::fs::write(path.join(format!("new{file}.txt")), "x").unwrap();
            }
            paths.push(path);
        }

        let tasks = list(repo.0.to_str().unwrap());

        let mut seen = Vec::new();
        for task in &tasks {
            seen.push((task.branch.clone().unwrap_or_default(), task.status.untracked));
        }
        let mut expected = vec![(crate::vcs::current_branch(repo.0.to_str().unwrap()).unwrap(), 0)];
        for index in 1..=5u32 {
            expected.push((format!("t{index}"), index));
        }
        assert_eq!(seen, expected);
        for path in paths.iter().skip(1) {
            let _ = std::fs::remove_dir_all(path);
        }
    }

    #[test]
    fn a_task_with_uncommitted_work_is_refused_unless_forced() {
        let task = crate::test_support::repo("refused");
        crate::test_support::commit_file(&task.0, "base\n", "base");
        let path = task.0.to_str().unwrap();
        assert!(refused_without_force(path, false).is_none());

        std::fs::write(task.0.join("new.txt"), "x").unwrap();
        assert!(refused_without_force(path, false).is_some());
        assert!(refused_without_force(path, true).is_none());
    }

    #[test]
    fn status_counts_each_kind_of_change() {
        let status = parse_status("M  staged.rs\n M unstaged.rs\n?? nuevo.rs\n");
        assert_eq!(status.staged, 1);
        assert_eq!(status.unstaged, 1);
        assert_eq!(status.untracked, 1);
        assert_eq!(status.total, 3);
    }

    #[test]
    fn a_file_both_staged_and_modified_counts_in_both() {
        // It's one file, but two things to do with it.
        let status = parse_status("MM ambos.rs\n");
        assert_eq!(status.staged, 1);
        assert_eq!(status.unstaged, 1);
        assert_eq!(status.total, 1);
    }

    #[test]
    fn a_clean_worktree_has_nothing() {
        assert_eq!(parse_status("").total, 0);
    }

    #[test]
    fn ahead_behind_reads_the_two_counts_in_order() {
        // `rev-list --left-right --count @{u}...HEAD` gives "behind   ahead".
        assert_eq!(parse_ahead_behind("2\t5"), (5, 2));
    }

    #[test]
    fn ahead_behind_of_a_synced_branch_is_zero() {
        assert_eq!(parse_ahead_behind("0\t0"), (0, 0));
    }

    #[test]
    fn ahead_behind_survives_garbage() {
        assert_eq!(parse_ahead_behind(""), (0, 0));
    }

    #[test]
    fn the_state_names_what_you_have_to_do() {
        assert_eq!(sync_state(0, 0), "synced");
        assert_eq!(sync_state(3, 0), "ahead");
        assert_eq!(sync_state(0, 2), "behind");
        assert_eq!(sync_state(3, 2), "diverged");
    }

    #[test]
    fn a_commit_needs_a_real_message() {
        assert!(check_message("arregla el parseo").is_ok());
        assert!(check_message("   ").is_err());
        assert!(check_message("").is_err());
    }


    #[test]
    fn creating_a_task_at_a_chosen_path_refuses_unsafe_names_and_taken_paths() {
        use crate::test_support::{commit_file, repo};
        let repo = repo("task-create-at");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let base = crate::vcs::current_branch(root).unwrap();
        let task = repo.0.parent().unwrap().join(format!(
            "{}-at",
            repo.0.file_name().unwrap().to_string_lossy()
        ));
        let task_path = task.to_str().unwrap();

        assert!(create_at(root, task_path, "--flag", &base).is_err());
        assert!(create_at(root, task_path, "tarea", "../evil").is_err());
        create_at(root, task_path, "tarea", &base).unwrap();
        assert!(task.join(".git").exists());
        // The second time the path is already taken.
        assert!(create_at(root, task_path, "otra", &base).is_err());

        remove(root, task_path, true).unwrap();
        assert!(!task.exists());
    }

    /// Only the worktree goes: its branch, with whatever it holds, stays as it is.
    #[test]
    fn deleting_a_worktree_leaves_its_branch_as_it_is() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("task-delete");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let task = repo.0.parent().unwrap().join(format!("{}-gone", repo.0.file_name().unwrap().to_string_lossy()));
        run(&repo.0, &["worktree", "add", "-b", "borrable", task.to_str().unwrap()]);

        delete(root, task.to_str().unwrap(), false).unwrap();

        assert!(!task.exists());
        assert!(crate::vcs::list_branches(root).contains(&"borrable".to_string()));
    }

    #[test]
    fn the_repo_s_worktrees_folder_goes_with_its_last_worktree() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("task-holder");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let first = bento_core::worktree_names::folder(root, "feat/a");
        let second = bento_core::worktree_names::folder(root, "feat/b");
        run(&repo.0, &["worktree", "add", "-q", "-b", "feat/a", &first]);
        run(&repo.0, &["worktree", "add", "-q", "-b", "feat/b", &second]);
        let holder = std::path::Path::new(&first).parent().unwrap().to_path_buf();

        delete(root, &first, false).unwrap();
        assert!(holder.exists(), "it still holds feat/b");
        delete(root, &second, false).unwrap();

        assert!(!holder.exists());
    }

    #[test]
    fn a_task_with_unsaved_changes_is_kept_unless_forced() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("task-delete-guard");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let task = bento_core::worktree_names::folder(root, "feat/dirty");
        run(&repo.0, &["worktree", "add", "-q", "-b", "feat/dirty", &task]);
        std::fs::write(std::path::Path::new(&task).join("wip.txt"), "wip").unwrap();

        assert!(delete_task(root, &task, false).is_err());
        assert!(std::path::Path::new(&task).exists(), "nothing was lost");
        delete_task(root, &task, true).unwrap();
        assert!(!std::path::Path::new(&task).exists());
    }

    #[test]
    fn a_task_whose_git_link_broke_can_still_be_removed() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("task-remove");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let task = repo.0.parent().unwrap().join(format!("{}-task", repo.0.file_name().unwrap().to_string_lossy()));
        run(&repo.0, &["worktree", "add", "-b", "tarea", task.to_str().unwrap()]);
        // The link is broken: git will say "not a working tree".
        std::fs::remove_file(task.join(".git")).unwrap();
        remove(root, task.to_str().unwrap(), false).unwrap();
        assert!(!task.exists());
    }

    #[test]
    fn unsaved_work_still_blocks_removing_a_task() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("task-dirty");
        commit_file(&repo.0, "root\n", "root");
        let root = repo.0.to_str().unwrap();
        let task = repo.0.parent().unwrap().join(format!("{}-dirty", repo.0.file_name().unwrap().to_string_lossy()));
        run(&repo.0, &["worktree", "add", "-b", "sucia", task.to_str().unwrap()]);
        std::fs::write(task.join("nuevo.txt"), "sin guardar").unwrap();
        assert!(remove(root, task.to_str().unwrap(), false).is_err());
        assert!(task.exists(), "no se borra lo que tiene trabajo sin guardar");
        let _ = remove(root, task.to_str().unwrap(), true);
    }

    #[test]
    fn a_task_name_cannot_smuggle_a_flag_or_a_path() {
        assert!(check_task_name("feat/nueva").is_ok());
        assert!(check_task_name("--force").is_err());
        assert!(check_task_name("../fuera").is_err());
        assert!(check_task_name("").is_err());
    }
}
