/// The scope of the terminal docked to a task: one string for every client,
/// whatever trailing slash the path came with.
pub fn task_scope(path: &str) -> String {
    format!("task:{}", path.trim_end_matches('/'))
}

/// Whether a terminal of `scope` is the task's at `task`; with no task,
/// whether it is a general one, opened for nothing in particular.
pub fn belongs(scope: Option<&str>, task: Option<&str>) -> bool {
    scope == task.map(task_scope).as_deref()
}
