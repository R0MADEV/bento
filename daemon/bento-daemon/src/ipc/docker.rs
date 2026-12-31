//! The `docker.*` half of the IPC dispatch: containers, compose isolation and
//! devcontainers. Listing and reading logs also go over HTTP (phone); starting,
//! stopping and preparing environments, only over this socket, which is local —
//! see docs/remote-exposure.md.

use serde_json::{json, Value};

use super::{fail, ok, Request};

/// Handles a `docker.*` command. `cmd` is already known to start with `docker.`;
/// anything unknown answers like any other unknown command.
pub(crate) fn dispatch(cmd: &str, req: &Request, send: &impl Fn(String)) {
    match cmd {
        "docker.list" => send(ok(&req.id, json!(bento_docker::list()))),

        "docker.logs" => match &req.data {
            Some(id) => match bento_docker::logs(id, req.rows.unwrap_or(200) as u32) {
                Ok(logs) => send(ok(&req.id, json!(logs))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "data (container) required".into())),
        },

        "docker.start" | "docker.stop" | "docker.restart" => match &req.data {
            Some(id) => {
                let action = cmd.trim_start_matches("docker.");
                match bento_docker::action(action, id) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "data (container) required".into())),
        },

        // Isolate a worktree's compose so its stack can coexist with the
        // main repo's. `cwd` is the worktree.
        "docker.isolate" => match &req.cwd {
            Some(worktree) => match bento_docker::isolate::isolate(worktree) {
                Ok(result) => send(ok(&req.id, json!(result))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // Starts the task's stack as the desktop does (`compose::up_task`).
        "docker.up" => match &req.cwd {
            Some(worktree) => match bento_docker::compose::up_task(worktree) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        "docker.devcontainers" => match &req.cwd {
            Some(worktree) => send(ok(
                &req.id,
                json!(bento_docker::devcontainer::find_devcontainer_dirs(worktree)),
            )),
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // `path` is the chosen `.devcontainer`; without it, it only works if there's one.
        "docker.devcontainer_isolate" => match &req.cwd {
            Some(worktree) => {
                // What the request leaves out is the project's own
                // (`bento_review::devcontainer_env`): `bento docker prepare`
                // then needs no flags.
                match bento_review::devcontainer_env::isolate(
                    worktree,
                    req.recipes_dir.as_deref(),
                    req.data.as_deref(),
                    req.path.clone(),
                    req.force.unwrap_or(false),
                ) {
                    Ok(result) => send(ok(&req.id, json!(result))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // Starts a prepared devcontainer as "Reopen in Container" would, with
        // VS Code's own tool, isolated and touching no file of the project.
        "docker.devcontainer_up" => match &req.cwd {
            Some(worktree) => match bento_docker::devcontainer::launch::up(worktree) {
                Ok(started) => send(ok(&req.id, json!(started))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // Whether each page of a worktree opens, and why not.
        "docker.page_checks" => match &req.cwd {
            Some(worktree) => send(ok(&req.id, json!(bento_docker::page_state::page_checks(worktree)))),
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // Main's names as the worktree's own addresses.
        "docker.own_names" => match &req.cwd {
            Some(worktree) => send(ok(&req.id, json!(bento_docker::own_names::worktree_own_names(worktree)))),
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // The services of a devcontainer that do not run its plan now.
        "docker.devcontainer_pending" => match &req.cwd {
            Some(worktree) => send(ok(&req.id, json!(bento_docker::devcontainer::applied::pending(worktree)))),
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        // The names this machine's proxy answers that the worktree's own
        // browser takes to the worktree's services (`host_names`).
        "docker.host_names" => match &req.cwd {
            Some(worktree) => send(ok(&req.id, json!(bento_docker::host_names_discovery::worktree_named_routes(worktree)))),
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        "docker.devcontainer_urls" => match &req.cwd {
            Some(worktree) => {
                match bento_review::devcontainer_env::urls(worktree, req.path.clone()) {
                    Ok(urls) => send(ok(&req.id, json!(urls))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        "docker.recipe_status" => match &req.cwd {
            Some(worktree) => {
                match bento_docker::devcontainer::isolate::devcontainer_recipe_status(
                    worktree,
                    req.path.clone(),
                ) {
                    Ok(status) => send(ok(&req.id, json!(status))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        "docker.recipe_preview" => match &req.cwd {
            Some(worktree) => {
                match bento_review::devcontainer_env::preview(worktree, req.recipes_dir.as_deref(), req.data.as_deref()) {
                    Ok(preview) => send(ok(&req.id, json!(preview))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn answer(request: Value) -> Value {
        let req: Request = serde_json::from_value(request).expect("request");
        let cmd = req.cmd.clone();
        let answers = std::cell::RefCell::new(Vec::new());
        dispatch(&cmd, &req, &|line: String| answers.borrow_mut().push(line));
        let line = answers.into_inner().pop().expect("an answer");
        serde_json::from_str(&line).expect("json")
    }

    /// Starting a task's stack is the same for every client: the CLI and the
    /// phone start it as the desktop does.
    #[test]
    fn a_task_without_a_compose_has_no_stack_to_start() {
        let missing = answer(json!({ "id": "1", "cmd": "docker.up" }));
        assert_eq!(missing["error"], "cwd (worktree) required");
        let folder = std::env::temp_dir().join(format!("bento-up-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let reply = answer(json!({ "id": "1", "cmd": "docker.up", "cwd": folder }));
        assert_eq!(reply["error"], "no-compose");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
