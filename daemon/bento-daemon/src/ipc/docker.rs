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
                // (`bento_review::project_settings`): `bento docker prepare` then
                // needs no flags.
                let saved = bento_review::project_settings::load(worktree);
                let asked_key = req.data.clone().filter(|key| !key.is_empty());
                let project_key = asked_key.unwrap_or_else(|| bento_review::project_settings::project_key(&bento_review::project_settings::main_folder(worktree).unwrap_or_default(), &saved));
                let devcontainer = req.path.clone().or(saved.devcontainer_dir);
                if !bento_docker::compose_yaml::valid_project_key(&project_key) {
                    return send(fail(&req.id, "invalid project key".into()));
                }
                match bento_docker::devcontainer::isolate::isolate_devcontainer(
                    worktree,
                    req.recipes_dir.as_deref(),
                    &project_key,
                    devcontainer,
                    req.force.unwrap_or(false),
                ) {
                    Ok(result) => send(ok(&req.id, json!(result))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        "docker.devcontainer_urls" => match &req.cwd {
            Some(worktree) => {
                let devcontainer = req.path.clone().or(bento_review::project_settings::load(worktree).devcontainer_dir);
                match bento_docker::devcontainer::isolate::devcontainer_urls(worktree, devcontainer) {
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
                let project_key = req.data.clone().unwrap_or_default();
                if !std::path::Path::new(worktree).is_dir() {
                    return send(fail(&req.id, "invalid worktree".into()));
                }
                if !bento_docker::compose_yaml::valid_project_key(&project_key) {
                    return send(fail(&req.id, "invalid project key".into()));
                }
                send(ok(
                    &req.id,
                    json!(bento_docker::devcontainer::recipe::recipe_preview(
                        req.recipes_dir.as_deref(),
                        &project_key,
                        worktree,
                    )),
                ))
            }
            None => send(fail(&req.id, "cwd (worktree) required".into())),
        },

        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}
