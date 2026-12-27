//! The `tasks.*` half of the IPC dispatch: worktrees, their commits, interactive
//! rebase and backups. Reading also goes over HTTP (phone); writing, only
//! over this socket, which is local — see docs/remote-exposure.md.

use serde_json::{json, Value};

use super::task_log::logged;
use super::{fail, ok, Request};

/// Handles a `tasks.*` command. `cmd` is already known to start with `tasks.`;
/// anything unknown answers like any other unknown command.
pub(crate) fn dispatch(cmd: &str, req: &Request, manager: &bento_core::PtyManager, send: &impl Fn(String)) {
    match cmd {
        "tasks.list" => match &req.cwd {
            Some(cwd) => send(ok(&req.id, json!(bento_review::tasks::list(cwd)))),
            None => send(fail(&req.id, "cwd required".into())),
        },

        // The list with each row's counts and docker state: what the CLI's
        // rail shows, in one answer instead of one request per task.
        "tasks.overview" => match &req.cwd {
            Some(cwd) => {
                // Counted against the project's own base when none is asked
                // (`bento_review::project_settings`), as for the phone.
                let base = bento_review::project_settings::base_with(req.base.as_deref(), &bento_review::project_settings::load(cwd));
                let mut rows = super::task_overview::overview_from(cwd, base.as_deref(), bento_docker::list);
                crate::task_agents::fill(&mut rows, manager);
                send(ok(&req.id, json!(rows)))
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        // The agents at work in each of these tasks (their folders), with what
        // they are doing: the desktop's task rows, by the rule every client uses.
        "tasks.agents" => {
            let tasks = req.paths.clone().unwrap_or_default();
            let placed = crate::task_agents::place(crate::task_agents::running(manager), &tasks);
            send(ok(&req.id, json!(placed)))
        }

        // A task from just its name, as the app's "Nueva tarea…" makes it.
        // `cwd` is the repo.
        // Its Docker stack is isolated with it, for every client: `isolate`
        // what that did, `noCompose` when there is no stack to isolate (the
        // app then offers a devcontainer), `isolateError` why it could not.
        "tasks.new" => match (&req.cwd, &req.data) {
            (Some(repo), Some(name)) => match bento_review::task_names::create_named(repo, name) {
                Ok(path) => send(ok(&req.id, created(path))),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd (repo) and data (name) required".into())),
        },

        // Deleting a task, for every client: its stack stopped, the worktree
        // and the branch it is on gone, its terminals closed (they have no
        // folder left) and its agents' history dropped. `cwd` is the repo;
        // `force` deletes it with uncommitted changes.
        "tasks.delete" => match (&req.cwd, &req.path) {
            (Some(repo), Some(path)) => {
                if let Some(refused) = bento_review::tasks::refused_without_force(path, req.force.unwrap_or(false)) {
                    send(fail(&req.id, refused));
                    return;
                }
                let _ = bento_docker::compose::down_task(path);
                match bento_review::tasks::delete(repo, path, req.force.unwrap_or(false)) {
                    Ok(()) => {
                        manager.close_scope(&bento_core::task_scope(path));
                        let _ = bento_sessions::history_clear(&format!("bento.agents.wt:{path}"));
                        send(ok(&req.id, Value::Null))
                    }
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd (repo) and path required".into())),
        },

        // A word across the task's files (`data`), changed or not. `cwd` is
        // the task.
        "tasks.grep" => match (&req.cwd, &req.data) {
            (Some(cwd), Some(query)) => match bento_review::grep::grep(cwd, query) {
                Ok(found) => send(ok(&req.id, json!(found))),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and data (query) required".into())),
        },

        "tasks.commit" => match (&req.cwd, &req.data) {
            (Some(cwd), Some(message)) => match logged(req, bento_review::tasks::commit(cwd, message, req.force.unwrap_or(false))) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and data (message) required".into())),
        },

        "tasks.sync" => match &req.cwd {
            Some(cwd) => match logged(req, bento_review::tasks::sync(cwd)) {
                Ok(out) => send(ok(&req.id, json!(out))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.push" => match &req.cwd {
            Some(cwd) => match logged(req, bento_review::tasks::push(cwd, req.force.unwrap_or(false))) {
                Ok(out) => {
                    // A push moves the pull request's checks: asked now, not in a minute.
                    crate::pull_requests::refresh(cwd);
                    send(ok(&req.id, json!(out)))
                }
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.rebase" => match (&req.cwd, &req.base) {
            (Some(cwd), Some(base)) => {
                // Without an explicit plan, all `pick`: rebase without reordering.
                let todo = match &req.paths {
                    Some(lines) if !lines.is_empty() => Ok(lines.clone()),
                    _ => bento_review::rebase::plain_todo(cwd, base),
                };
                match logged(req, todo.and_then(|todo| bento_review::rebase::start(cwd, base, &todo))) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd and base required".into())),
        },

        "tasks.rebase_status" => match &req.cwd {
            Some(cwd) => match bento_review::rebase::status(cwd) {
                Ok(status) => send(ok(&req.id, json!(status))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.rebase_continue" => match &req.cwd {
            Some(cwd) => match logged(req, bento_review::rebase::continue_rebase(cwd)) {
                Ok(out) => send(ok(&req.id, json!(out))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.rebase_abort" => match &req.cwd {
            Some(cwd) => match logged(req, bento_review::rebase::abort(cwd)) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        // Reading the state and history: works the same from the phone as from
        // the CLI, and writes nothing.
        // A task's changed files, read and cut per file in one go
        // (`bento_review::changes::of_worktree`).
        "tasks.changes" => match &req.cwd {
            Some(cwd) => match bento_review::changes::of_worktree(cwd) {
                Ok(changes) => send(ok(&req.id, json!(changes))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.status" => match &req.cwd {
            Some(cwd) => match bento_review::status::status(cwd) {
                Ok(status) => send(ok(&req.id, json!(status))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.diff" => match &req.cwd {
            Some(cwd) => {
                let diff = match &req.base {
                    Some(base) => bento_review::status::review_worktree_diff(cwd, base),
                    None => bento_review::status::worktree_diff(cwd),
                };
                match diff {
                    Ok(out) => send(ok(&req.id, json!(out))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.log" => match &req.cwd {
            Some(cwd) => match bento_review::log::log(cwd, req.limit.unwrap_or(30), false) {
                Ok(entries) => send(ok(&req.id, json!(entries))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        // Commits the task has that its base on origin does not, and the
        // other way round: the row's ↑/↓. The base defaults to the repo's own.
        "tasks.ahead_behind" => match &req.cwd {
            Some(cwd) => match bento_review::tasks::ahead_behind_of(cwd, req.base.as_deref()) {
                Ok((ahead, behind)) => send(ok(&req.id, json!({ "ahead": ahead, "behind": behind }))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        // The task's pull request, if its branch has one: the same call the
        // app makes (`git_pr_status`), so all three show the same badge.
        "tasks.pr" => match &req.cwd {
            Some(cwd) => match bento_review::pr::status(cwd) {
                Ok(status) => {
                    // What was just asked is what every client's badge shows.
                    crate::pull_requests::remember(cwd, status.clone());
                    send(ok(&req.id, json!(status)))
                }
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.upstream" => match &req.cwd {
            Some(cwd) => match bento_review::sync::upstream_status(cwd) {
                Ok(status) => send(ok(&req.id, json!(status))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        // Which commit of the task your uncommitted change belongs to.
        // Without `data` the worktree diff is used, which is the normal case.
        "tasks.fixup" => match &req.cwd {
            Some(cwd) => {
                let patch = match &req.data {
                    Some(patch) => patch.clone(),
                    None => bento_review::status::worktree_diff(cwd).unwrap_or_default(),
                };
                match bento_review::recommend::fixup_targets(cwd, &req.base_or_default(cwd), &patch, req.paths.as_deref()) {
                    Ok(targets) => send(ok(&req.id, json!(targets))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.backups" => match &req.cwd {
            Some(cwd) => match bento_review::backup::list(cwd) {
                Ok(list) => send(ok(&req.id, json!(list))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "tasks.restore" => match &req.cwd {
            Some(cwd) => match logged(req, bento_review::backup::restore(cwd, req.data.clone())) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },
        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}

/// A task just made, with its stack isolated: what `tasks.new` answers.
fn created(path: String) -> Value {
    let isolated = bento_docker::isolate::isolate(&path);
    created_with(path, isolated)
}

fn created_with<T: serde::Serialize>(path: String, isolated: Result<T, String>) -> Value {
    let (isolate, error) = match isolated {
        Ok(result) => (json!(result), None),
        Err(error) => (Value::Null, Some(error)),
    };
    let no_compose = error.as_deref() == Some("no-compose");
    json!({ "path": path, "isolate": isolate, "noCompose": no_compose, "isolateError": error.filter(|_| !no_compose) })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_task_without_a_stack_is_made_and_says_so_without_an_error() {
        let made = super::created_with::<()>("/r/wt".into(), Err("no-compose".into()));
        assert_eq!(made, json!({ "path": "/r/wt", "isolate": null, "noCompose": true, "isolateError": null }));
        let failed = super::created_with::<()>("/r/wt".into(), Err("docker no responde".into()));
        assert_eq!((failed["noCompose"].clone(), failed["isolateError"].clone()), (json!(false), json!("docker no responde")));
        let isolated = super::created_with("/r/wt".into(), Ok(json!({ "project": "wt" })));
        assert_eq!(isolated["isolate"], json!({ "project": "wt" }));
    }

    use super::*;

    fn answer(request: Value) -> Value {
        let req: Request = serde_json::from_value(request).expect("request");
        let cmd = req.cmd.clone();
        let answers = std::cell::RefCell::new(Vec::new());
        dispatch(&cmd, &req, &bento_core::PtyManager::new(), &|line: String| answers.borrow_mut().push(line));
        let line = answers.into_inner().pop().expect("an answer");
        serde_json::from_str(&line).expect("json")
    }

    #[test]
    fn ahead_behind_needs_the_task_folder() {
        let reply = answer(json!({ "id": "1", "cmd": "tasks.ahead_behind" }));
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], "cwd required");
    }

    /// Counted against `origin/<base>`, as the app counts it: a repository with
    /// no such branch has nothing to count against, and says so.
    #[test]
    fn ahead_behind_without_the_base_on_origin_is_an_error() {
        let repo = std::env::temp_dir().join(format!("bento-ab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap();
        let reply = answer(json!({ "id": "1", "cmd": "tasks.ahead_behind", "cwd": repo, "base": "main" }));
        assert_eq!(reply["ok"], false);
    }

    #[test]
    fn ahead_behind_counts_the_task_against_its_base_on_origin() {
        let root = std::env::temp_dir().join(format!("bento-ab-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (origin, repo) = (root.join("origin.git"), root.join("repo"));
        std::fs::create_dir_all(&repo).unwrap();
        let git = |dir: &std::path::Path, args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap()
                .status;
            assert!(status.success(), "git {args:?}");
        };
        git(&root, &["init", "-q", "--bare", "origin.git"]);
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        git(&repo, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&repo, &["push", "-q", "origin", "HEAD:main"]);
        git(&repo, &["fetch", "-q", "origin"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "task"]);
        let reply = answer(json!({ "id": "1", "cmd": "tasks.ahead_behind", "cwd": repo, "base": "main" }));
        assert_eq!(reply["data"], json!({ "ahead": 1, "behind": 0 }), "{reply}");
    }

    #[test]
    fn the_pr_of_a_task_needs_its_folder() {
        let reply = answer(json!({ "id": "1", "cmd": "tasks.pr" }));
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], "cwd required");
    }

    /// No PR is the usual case, not an error: a folder with no repository
    /// (nor any `gh` to ask) answers null, as the app's own call does.
    #[test]
    fn a_folder_without_a_pr_answers_null() {
        let folder = std::env::temp_dir();
        let reply = answer(json!({ "id": "1", "cmd": "tasks.pr", "cwd": folder }));
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["data"], Value::Null);
    }
}
