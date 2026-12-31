//! A task's terminal, opened from anywhere (desktop, phone, a restored agent),
//! learns its worktree's own port (`bento_docker::environment::local_port`)
//! and the compose files of its stack (`bento_docker::environment::compose_env`).

/// `env` plus the worktree's `PORT`/`BENTO_PORT` when `scope` is a task's
/// (`task:<worktree>`); unchanged for any other terminal.
pub(crate) fn with_worktree_port(scope: Option<&str>, mut env: Vec<(String, String)>) -> Vec<(String, String)> {
    // Tests never write the user's ledger.
    if cfg!(test) {
        return env;
    }
    let Some(worktree) = scope.and_then(|scope| scope.strip_prefix("task:")) else { return env };
    let port = bento_docker::isolate::worktree_port(worktree);
    let learned = bento_docker::environment::local_env(port, &env);
    env.extend(learned);
    // `docker compose` typed in it loads Bento's plan beside a project's own
    // override, as Bento's own runs do.
    env.extend(bento_docker::isolate::stack_env(worktree));
    env
}
