//! Which task a terminal works on, so every client shows a task's agents with
//! it: the one it is docked to, else the one whose folder holds where it runs.

/// The task of `tasks` (their folders) a terminal works on: the one its
/// `scope` docks it to, else the deepest folder that holds `cwd` (a worktree
/// inside the repo's folder is a task of its own).
pub fn task_of<'a>(scope: Option<&str>, cwd: &str, tasks: &'a [String]) -> Option<&'a str> {
    let mut deepest: Option<&str> = None;
    for task in tasks {
        if crate::belongs(scope, Some(task)) {
            return Some(task);
        }
        let is_deeper = deepest.is_none_or(|found| task.len() > found.len());
        if is_deeper && holds(task, cwd) {
            deepest = Some(task);
        }
    }
    deepest
}

/// Whether the folder `task` is `cwd` or one of its parents, whole names only.
fn holds(task: &str, cwd: &str) -> bool {
    let task = task.trim_end_matches('/');
    let Some(rest) = cwd.strip_prefix(task) else { return false };
    rest.is_empty() || rest.starts_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks() -> Vec<String> {
        ["/r/bento", "/r/bento-login", "/r/bento/.worktrees/fix"].map(String::from).to_vec()
    }

    #[test]
    fn a_terminal_docked_to_a_task_is_that_task_s() {
        let tasks = tasks();
        assert_eq!(task_of(Some("task:/r/bento-login"), "/somewhere/else", &tasks), Some("/r/bento-login"));
    }

    #[test]
    fn a_terminal_runs_in_the_task_whose_folder_holds_it() {
        let tasks = tasks();
        assert_eq!(task_of(None, "/r/bento-login/src", &tasks), Some("/r/bento-login"));
        assert_eq!(task_of(None, "/r/bento", &tasks), Some("/r/bento"));
    }

    /// A worktree inside the repo's folder is a task of its own.
    #[test]
    fn the_deepest_folder_wins() {
        let tasks = tasks();
        assert_eq!(task_of(None, "/r/bento/.worktrees/fix/app", &tasks), Some("/r/bento/.worktrees/fix"));
    }

    /// `/r/bento-login` is not inside `/r/bento`, though its name starts the same.
    #[test]
    fn a_folder_counts_whole() {
        let tasks = vec!["/r/bento".to_string()];
        assert_eq!(task_of(None, "/r/bento-login", &tasks), None);
        assert_eq!(task_of(None, "/home", &tasks), None);
    }
}
