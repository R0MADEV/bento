//! The `http.*` half of the IPC dispatch: what the HTTP client panel calls.
//! Read only — nothing of a project is started or changed — and only over
//! this socket, which is local (see docs/remote-exposure.md).

use serde_json::json;

use bento_review::http_collections as collections;

use super::{fail, ok, Request};

/// Handles an `http.*` command. `cmd` is already known to start with `http.`.
pub(crate) fn dispatch(cmd: &str, req: &Request, manager: &bento_core::PtyManager, send: &impl Fn(String)) {
    match cmd {
        // Main and every worktree of the project, with what each serves now.
        "http.environments" => match &req.cwd {
            Some(repo) => {
                let local_ports = |worktree: &str| manager.listening_ports_of(worktree);
                send(ok(&req.id, json!(bento_review::http_envs::environments(repo, local_ports))));
            }
            None => send(fail(&req.id, "cwd (repo) required".into())),
        },

        // The spec a service serves, looked for where frameworks put it.
        "http.discover" => match &req.data {
            Some(service_url) => send(ok(&req.id, json!(bento_review::openapi::discover(service_url)))),
            None => send(fail(&req.id, "data (service url) required".into())),
        },

        // The spec at the address given.
        "http.import" => match &req.data {
            Some(spec_url) => match bento_review::openapi::import(spec_url) {
                Ok(spec) => send(ok(&req.id, json!(spec))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "data (spec url) required".into())),
        },

        // A request sent as the core sends it: answered `{ Ok: response }`, or
        // `{ Err: why }` when it was not sent (parameters to fill) or failed.
        "http.send" => match req.data.as_deref().map(serde_json::from_str::<bento_review::http_request::HttpRequest>) {
            Some(Ok(request)) => send(ok(&req.id, json!(bento_review::http_request::send(&request)))),
            Some(Err(e)) => send(fail(&req.id, e.to_string())),
            None => send(fail(&req.id, "data (request) required".into())),
        },

        // The environment and service picked among those listed.
        "http.choose" => match req.data.as_deref().map(serde_json::from_str::<Choosing>) {
            Some(Ok(choosing)) => {
                let picked = bento_review::http_request::choose(&choosing.environments, choosing.environment.as_deref(), choosing.service.as_deref());
                send(ok(&req.id, json!(picked)));
            }
            Some(Err(e)) => send(fail(&req.id, e.to_string())),
            None => send(fail(&req.id, "data (environments) required".into())),
        },

        // The project's collections, shared by main and its worktrees.
        "http.collections" => match &req.cwd {
            Some(project) => send(ok(&req.id, json!(collections::load(project)))),
            None => send(fail(&req.id, "cwd (project) required".into())),
        },

        "http.collection_save" | "http.collections_migrate" | "http.collection_remove" | "http.collection_rename" => {
            let (Some(project), Some(data)) = (&req.cwd, &req.data) else {
                send(fail(&req.id, "cwd (project) and data required".into()));
                return;
            };
            match changed(cmd, project, data, req.title.as_deref()) {
                Ok(list) => send(ok(&req.id, json!(list))),
                Err(e) => send(fail(&req.id, e)),
            }
        }

        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}

/// What `http.choose` is given: the environments listed and the names picked.
#[derive(serde::Deserialize)]
struct Choosing {
    environments: Vec<bento_review::http_envs::HttpEnvironment>,
    environment: Option<String>,
    service: Option<String>,
}

/// The project's collections after `cmd`: a spec saved (`data` its JSON),
/// those kept before by the desktop brought in, one removed or renamed
/// (`data` its id, `title` its new name).
fn changed(cmd: &str, project: &str, data: &str, title: Option<&str>) -> Result<Vec<collections::ApiCollection>, String> {
    match cmd {
        "http.collection_save" => {
            let spec: bento_review::openapi::ApiSpec = serde_json::from_str(data).map_err(|e| e.to_string())?;
            collections::update(project, |list| collections::with_spec(list, &spec))
        }
        "http.collections_migrate" => {
            let legacy: Vec<collections::LegacyCollection> = serde_json::from_str(data).map_err(|e| e.to_string())?;
            collections::update(project, |list| collections::with_legacy(list, &legacy))
        }
        "http.collection_remove" => collections::update(project, |list| collections::without(list, data)),
        _ => {
            let name = title.ok_or("title (name) required")?;
            collections::update(project, |list| collections::renamed(list, data, name))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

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
    fn environments_need_the_project() {
        let reply = answer(json!({ "id": "1", "cmd": "http.environments" }));
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], "cwd (repo) required");
    }

    #[test]
    fn a_project_without_worktrees_is_main_alone() {
        let repo = std::env::temp_dir().join(format!("bento-http-envs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap();
        let repo = repo.canonicalize().unwrap();
        let reply = answer(json!({ "id": "1", "cmd": "http.environments", "cwd": repo }));
        assert_eq!(reply["ok"], true, "{reply}");
        let environments = reply["data"].as_array().expect("a list");
        assert_eq!(environments.len(), 1);
        assert_eq!(environments[0]["isMain"], true);
        assert_eq!(environments[0]["path"], repo.to_string_lossy().as_ref());
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn discovering_and_importing_need_the_address() {
        assert_eq!(answer(json!({ "id": "1", "cmd": "http.discover" }))["error"], "data (service url) required");
        assert_eq!(answer(json!({ "id": "1", "cmd": "http.import" }))["error"], "data (spec url) required");
    }

    #[test]
    fn a_service_that_does_not_answer_has_no_spec() {
        // Port 9 (discard) on this machine: nothing listens there.
        let reply = answer(json!({ "id": "1", "cmd": "http.discover", "data": "http://127.0.0.1:9" }));
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["data"], Value::Null);
        let failed = answer(json!({ "id": "1", "cmd": "http.import", "data": "http://127.0.0.1:9/openapi.json" }));
        assert_eq!(failed["ok"], false);
    }

    #[test]
    fn collections_need_the_project_and_what_changes() {
        assert_eq!(answer(json!({ "id": "1", "cmd": "http.collections" }))["error"], "cwd (project) required");
        for cmd in ["http.collection_save", "http.collections_migrate", "http.collection_remove", "http.collection_rename"] {
            let reply = answer(json!({ "id": "1", "cmd": cmd, "cwd": "/r/aps" }));
            assert_eq!(reply["error"], "cwd (project) and data required", "{cmd}");
        }
    }

    #[test]
    fn a_spec_that_is_not_json_is_refused_before_anything_is_saved() {
        let reply = answer(json!({ "id": "1", "cmd": "http.collection_save", "cwd": "/r/aps", "data": "nope" }));
        assert_eq!(reply["ok"], false);
    }

    #[test]
    fn a_request_with_parameters_to_fill_comes_back_unsent() {
        let request = json!({ "method": "GET", "url": "http://127.0.0.1:9/users/{id}", "headers": "", "body": "" }).to_string();
        let reply = answer(json!({ "id": "1", "cmd": "http.send", "data": request }));
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["data"], json!({ "Err": { "kind": "missingParams", "detail": ["id"] } }));
        assert_eq!(answer(json!({ "id": "1", "cmd": "http.send" }))["error"], "data (request) required");
    }

    #[test]
    fn the_service_named_is_picked_in_the_environment_named() {
        let environments = json!([
            { "path": "/r/aps", "branch": "main", "isMain": true, "origin": "task", "services": [{ "service": "client", "url": "http://localhost:3000/", "base": "http://localhost:3000" }] },
            { "path": "/r/wt", "branch": "feat", "isMain": false, "origin": "review", "services": [{ "service": "client", "url": "http://localhost:20225/", "base": "http://localhost:20225" }] },
        ]);
        let data = json!({ "environments": environments, "environment": "/r/wt", "service": "client" }).to_string();
        let reply = answer(json!({ "id": "1", "cmd": "http.choose", "data": data }));
        assert_eq!(reply["data"]["environment"]["path"], "/r/wt");
        assert_eq!(reply["data"]["service"]["base"], "http://localhost:20225");
    }

    #[test]
    fn an_unknown_http_command_says_so() {
        let reply = answer(json!({ "id": "1", "cmd": "http.nope" }));
        assert_eq!(reply["error"], "unknown command: http.nope");
    }
}
