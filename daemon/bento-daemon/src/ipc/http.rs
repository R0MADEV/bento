//! The `http.*` half of the IPC dispatch: what the HTTP client panel calls.
//! Read only — nothing of a project is started or changed — and only over
//! this socket, which is local (see docs/remote-exposure.md).

use serde_json::json;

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

        other => send(fail(&req.id, format!("unknown command: {other}"))),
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
    fn an_unknown_http_command_says_so() {
        let reply = answer(json!({ "id": "1", "cmd": "http.nope" }));
        assert_eq!(reply["error"], "unknown command: http.nope");
    }
}
