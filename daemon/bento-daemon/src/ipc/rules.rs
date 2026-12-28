//! The `rules.*` half of the IPC dispatch: the rule files Bento writes into
//! every task's and review's worktree for its agents (`bento_review::rules`).
//! Over this socket only, which is local — see docs/remote-exposure.md.

use serde_json::{json, Value};

use super::{fail, ok, Request};

#[derive(serde::Deserialize)]
struct Choose {
    kind: bento_review::rules::Kind,
    name: String,
    chosen: bool,
}

/// One entry per open task: its folder and what was written, or why not.
pub(crate) fn applied_json(results: Vec<(String, Result<bento_review::rules::Applied, String>)>) -> Value {
    let rows: Vec<Value> = results
        .into_iter()
        .map(|(path, result)| match result {
            Ok(applied) => json!({ "path": path, "applied": applied }),
            Err(error) => json!({ "path": path, "error": error }),
        })
        .collect();
    json!(rows)
}

/// Handles a `rules.*` command. `title` names a rule; `data` is its text, or
/// the project's sets as JSON; `cwd` is the project (absent: the global rules,
/// every project's); `path` a worktree.
pub(crate) fn dispatch(cmd: &str, req: &Request, send: &impl Fn(String)) {
    use bento_review::rules;
    match cmd {
        "rules.list" => send(ok(&req.id, json!(rules::list(req.cwd.as_deref())))),

        // Every project with all its rules, the global ones apart: the panel.
        // `cwd` marks the project it is opened on, a task's worktree included.
        "rules.tree" => send(ok(&req.id, json!(rules::tree(req.cwd.as_deref())))),

        // One project's rules: what the CLI paints. the global rules, the project's own and
        // which are chosen for its tasks and its reviews, in order.
        "rules.overview" => send(ok(&req.id, json!(rules::overview(req.cwd.as_deref())))),

        // `data`: {"kind": "task"|"review", "name": …, "chosen": bool}.
        "rules.choose" => match (&req.cwd, &req.data) {
            (Some(project), Some(raw)) => match serde_json::from_str::<Choose>(raw) {
                Ok(choice) => match rules::choose(project, choice.kind, &choice.name, choice.chosen) {
                    Ok(sets) => send(ok(&req.id, json!(sets))),
                    Err(e) => send(fail(&req.id, e)),
                },
                Err(e) => send(fail(&req.id, format!("invalid choice: {e}"))),
            },
            _ => send(fail(&req.id, "cwd (project) and data (choice JSON) required".into())),
        },

        // The project's task rules written again into all its open tasks.
        "rules.applyOpen" => match &req.cwd {
            Some(project) => send(ok(&req.id, applied_json(rules::apply_open_tasks(project)))),
            None => send(fail(&req.id, "cwd (project) required".into())),
        },

        "rules.get" => match &req.title {
            Some(name) => match rules::read(req.cwd.as_deref(), name) {
                Ok(text) => send(ok(&req.id, json!(text))),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "title (rule name) required".into())),
        },

        "rules.save" => match (&req.title, &req.data) {
            (Some(name), Some(text)) => match rules::save(req.cwd.as_deref(), name, text) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "title (rule name) and data (text) required".into())),
        },

        "rules.delete" => match &req.title {
            Some(name) => match rules::delete(req.cwd.as_deref(), name) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "title (rule name) required".into())),
        },

        "rules.sets" => match &req.cwd {
            Some(project) => send(ok(&req.id, json!(rules::sets(project)))),
            None => send(fail(&req.id, "cwd (project) required".into())),
        },

        "rules.setsSave" => match (&req.cwd, &req.data) {
            (Some(project), Some(raw)) => match serde_json::from_str::<rules::RuleSets>(raw) {
                Ok(sets) => match rules::save_sets(project, &sets) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                },
                Err(e) => send(fail(&req.id, format!("invalid sets: {e}"))),
            },
            _ => send(fail(&req.id, "cwd (project) and data (sets JSON) required".into())),
        },

        // Writes the project's task rules again into an existing task, after
        // they were edited.
        "rules.apply" => match (&req.cwd, &req.path) {
            (Some(project), Some(worktree)) => {
                match rules::apply(project, std::path::Path::new(worktree), rules::Kind::Task) {
                    Ok(applied) => send(ok(&req.id, json!(applied))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd (project) and path (worktree) required".into())),
        },

        _ => send(fail(&req.id, format!("unknown command: {cmd}"))),
    }
}
