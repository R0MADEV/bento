//! The `review.*` half of the IPC dispatch: branches, files, PRs, the review
//! run itself and its checkpoints. Split out of `ipc/mod.rs` because the two
//! families have nothing to do with each other beyond sharing a socket.

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::{fail, ok, spawn_review_stream, Request};

/// Handles one `review.*` command. `cmd` is already known to start with
/// `review.`; anything unknown answers like any other unknown command.
pub(crate) fn dispatch(
    cmd: &str,
    req: &Request,
    send: &impl Fn(String),
    out: &mpsc::UnboundedSender<String>,
    review_tasks: &mut Vec<tokio::task::JoinHandle<()>>,
) {
    match cmd {
        // The worktree Tech Review looks at branch `data` in, made when it has
        // none (`review_task::ensure_task`): its page and environment open
        // there without launching a review.
        "review.worktree" => match (&req.cwd, &req.data) {
            (Some(repo), Some(branch)) => match review_worktree(repo, branch) {
                Ok(worktree) => send(ok(&req.id, json!(worktree))),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd (repo) and data (branch) required".into())),
        },

        "review.branches" => match &req.cwd {
            Some(cwd) => match crate::remote::review::list_branches(cwd) {
                Ok(branches) => send(ok(&req.id, json!(branches))),
                Err(error) => send(fail(&req.id, error)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.files" => match &req.cwd {
            Some(cwd) => {
                let base = &req.base_or_default(cwd);
                match bento_review::vcs::list_files_of(cwd, base, req.branch.as_deref()) {
                    Ok(list) => send(ok(&req.id, json!(list))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.file" => match (&req.cwd, &req.path) {
            (Some(cwd), Some(path)) => {
                let base = &req.base_or_default(cwd);
                match bento_review::vcs::file_diff_of(cwd, path, base, req.branch.as_deref()) {
                    Ok(diff) => send(ok(&req.id, json!(diff))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd and path required".into())),
        },

        "review.prs" => match &req.cwd {
            Some(cwd) => match crate::remote::review::list_prs(cwd) {
                Ok(json_str) => {
                    let data = serde_json::from_str::<Value>(&json_str).unwrap_or(Value::Null);
                    send(ok(&req.id, data));
                }
                Err(e) => send(fail(&req.id, e)),
            },
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.pr_diff" => match (&req.cwd, req.pr) {
            (Some(cwd), Some(pr)) => match crate::remote::review::pr_diff(cwd, pr) {
                Ok(diff) => send(ok(&req.id, json!(diff))),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and pr required".into())),
        },

        "review.pr_checks" => match (&req.cwd, req.pr) {
            (Some(cwd), Some(pr)) => match bento_review::pr::checks(cwd, pr) {
                Ok(data) => send(ok(&req.id, data)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and pr required".into())),
        },

        "review.pr_review_comments" => match (&req.cwd, req.pr) {
            (Some(cwd), Some(pr)) => match bento_review::pr::list_review_comments(cwd, pr) {
                Ok(data) => send(ok(&req.id, data)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and pr required".into())),
        },

        "review.pr_comments" => match (&req.cwd, req.pr) {
            (Some(cwd), Some(pr)) => match crate::remote::review::pr_comments(cwd, pr) {
                Ok(thread) => send(ok(&req.id, json!(thread))),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and pr required".into())),
        },

        "review.pr_comment_add" => match (&req.cwd, req.pr, &req.data) {
            (Some(cwd), Some(pr), Some(body)) => match crate::remote::review::add_comment(cwd, pr, body) {
                Ok(_) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd, pr and data required".into())),
        },

        "review.pr_comment_update" => match (&req.cwd, req.pr, req.comment_id, &req.data) {
            (Some(cwd), Some(pr), Some(id), Some(body)) => {
                match crate::remote::review::update_comment(cwd, pr, id, body) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr, comment_id and data required".into())),
        },

        "review.pr_comment_delete" => match (&req.cwd, req.pr, req.comment_id) {
            (Some(cwd), Some(pr), Some(id)) => match crate::remote::review::delete_comment(cwd, pr, id) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd, pr and comment_id required".into())),
        },

        // Line comments could be posted and read, but not replied to
        // or withdrawn: the thread was followed on GitHub.
        "review.pr_review_comment_reply" => match (&req.cwd, req.pr, req.comment_id, &req.data) {
            (Some(cwd), Some(pr), Some(id), Some(body)) => {
                match crate::remote::review::reply_review_comment(cwd, pr, id, body) {
                    Ok(url) => send(ok(&req.id, json!(url))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr, comment_id and data required".into())),
        },

        "review.pr_review_comment_update" => match (&req.cwd, req.pr, req.comment_id, &req.data) {
            (Some(cwd), Some(pr), Some(id), Some(body)) => {
                match crate::remote::review::update_review_comment(cwd, pr, id, body) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr, comment_id and data required".into())),
        },

        "review.pr_review_comment_delete" => match (&req.cwd, req.pr, req.comment_id) {
            (Some(cwd), Some(pr), Some(id)) => {
                match crate::remote::review::delete_review_comment(cwd, pr, id) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr and comment_id required".into())),
        },

        "review.ask" => match (&req.cwd, &req.question) {
            (Some(cwd), Some(question)) => {
                let cwd = cwd.clone();
                let base = req.base.clone();
                let agent = bento_review::agents::or_default(req.agent.as_deref()).to_string();
                let question = question.clone();
                let run_id = req.run_id.clone();
                send(ok(&req.id, json!({ "started": true })));
                let tx = spawn_review_stream(out.clone());
                // Not the connection's: closing it must not lose the answer,
                // which is finished and filed under the review either way.
                tokio::spawn(async move {
                    crate::remote::review::ask(&cwd, (base.as_deref(), run_id.as_deref()), &agent, &question, tx).await;
                });
            }
            _ => send(fail(&req.id, "cwd and question required".into())),
        },

        "review.run" => match &req.cwd {
            Some(cwd) => {
                let base = req.base_or_default(cwd);
                let cwd = cwd.clone();
                let branch = req.branch.clone();
                let context = req.context.clone();
                let agents = req.agents.clone().unwrap_or_default();
                send(ok(&req.id, json!({ "started": true })));
                let tx = spawn_review_stream(out.clone());
                review_tasks.push(tokio::spawn(async move {
                    crate::remote::review::run_review(cwd, base, branch, context, agents, tx).await;
                }));
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.checkpoint_save" => match (&req.cwd, &req.base, &req.content) {
            (Some(cwd), Some(base), Some(content)) => {
                // Sent by the client so the saves one review makes as it
                // goes land on one entry, and two reviews of the same branch
                // do not overwrite each other.
                // The branch reviewed, when the client named one; the sha, and
                // the branch when it didn't, are stamped by `save_checkpoint`.
                let cp = crate::remote::review::Checkpoint {
                    cwd: cwd.clone(),
                    base: base.clone(),
                    content: content.clone(),
                    saved_at: crate::remote::review::now_iso8601(),
                    run_id: req.run_id.clone(), project: None,
                    branch: req.branch.clone(),
                    commit: None,
                    session_id: req.session_id.clone(),
                    session_agent: req.agent.clone(),
                };
                match crate::remote::review::save_checkpoint(&cp) {
                    Ok(()) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, base and content required".into())),
        },

        // What was last said about the branch before reviewing it; running a
        // review is what keeps it (`bento_review::author_context`).
        "review.context" => match &req.cwd {
            Some(cwd) => send(ok(&req.id, json!(bento_review::author_context::of_review(cwd, req.branch.as_deref())))),
            None => send(fail(&req.id, "cwd required".into())),
        },

        // Kept by the branch reviewed (`branch`, or none for the checked-out
        // one); `base` is what an older client keyed them by, read until the
        // branch has its own.
        "review.viewed" => match &req.cwd {
            Some(cwd) => send(ok(&req.id, json!(bento_review::viewed::of_review(cwd, req.branch.as_deref(), req.base.as_deref())))),
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.viewed_set" => match (&req.cwd, &req.paths) {
            (Some(cwd), Some(paths)) => match bento_review::viewed::set_of_review(cwd, req.branch.as_deref(), req.base.as_deref(), paths) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and paths required".into())),
        },

        // A PR's conversations with their resolved mark, GitHub's:
        // the whole team sees it, unlike a local note per client.
        "review.pr_threads" => match (&req.cwd, req.pr) {
            (Some(cwd), Some(pr)) => match crate::remote::review::review_threads(cwd, pr) {
                Ok(threads) => send(ok(&req.id, threads)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and pr required".into())),
        },

        "review.pr_thread_resolve" => match (&req.cwd, req.pr, req.comment_id, req.resolved) {
            (Some(cwd), Some(pr), Some(comment), Some(resolved)) => {
                // By the comment, which is what clients know:
                // GitHub resolves threads, not individual comments.
                match crate::remote::review::review_threads(cwd, pr) {
                    Ok(threads) => match crate::remote::review::thread_of(&threads, comment) {
                        Some(thread) => {
                            match crate::remote::review::set_thread_resolved(cwd, &thread, resolved) {
                                Ok(()) => send(ok(&req.id, Value::Null)),
                                Err(e) => send(fail(&req.id, e)),
                            }
                        }
                        None => send(fail(&req.id, "ese comentario no está en ningún hilo".into())),
                    },
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr, comment_id and resolved required".into())),
        },

        "review.checkpoints" => match &req.cwd {
            Some(cwd) => send(ok(&req.id, json!(crate::remote::review::list_checkpoint_metas(cwd)))),
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.checkpoint_get" => match &req.cwd {
            // With a run id, that specific review; without one, the newest of
            // the branch `base` names (none: the checked-out one).
            Some(cwd) => {
                let found = match (&req.run_id, &req.base) {
                    (Some(run), Some(base)) => bento_review::checkpoints::get_run(cwd, base, run),
                    _ => bento_review::checkpoints::of_branch(cwd, req.base.as_deref()),
                };
                match found {
                    // With whether its branch moved on since, as the listing says it.
                    Some(cp) => {
                        let mut answer = serde_json::to_value(&cp).unwrap_or(Value::Null);
                        answer["stale"] = json!(bento_review::checkpoints::moved_on(&cp));
                        send(ok(&req.id, answer));
                    }
                    None => send(fail(&req.id, "no hay checkpoint guardado".into())),
                }
            }
            None => send(fail(&req.id, "cwd required".into())),
        },

        "review.checkpoint_delete" => match (&req.cwd, &req.base) {
            // Without the run id this only ever removed the runless entry, so
            // deleting a review from the history left its file untouched.
            (Some(cwd), Some(base)) => match crate::remote::review::delete_checkpoint(cwd, base, req.run_id.as_deref()) {
                Ok(()) => send(ok(&req.id, Value::Null)),
                Err(e) => send(fail(&req.id, e)),
            },
            _ => send(fail(&req.id, "cwd and base required".into())),
        },

        // Comment on a specific line of the diff, anchored to the PR's last
        // commit as in every client.
        "review.pr_inline_comment" => match (&req.cwd, req.pr, &req.path, req.line, &req.data) {
            (Some(cwd), Some(pr), Some(path), Some(line), Some(body)) => {
                // Anchored to the PR's own last commit (`bento_review::pr_comment`).
                match bento_review::pr_comment::add_line_comment(cwd, pr, path, line, req.start_line, body) {
                    Ok(url) => send(ok(&req.id, json!(url))),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr, path, line and data required".into())),
        },

        "review.pr_submit" => match (&req.cwd, req.pr, &req.event) {
            (Some(cwd), Some(pr), Some(event)) => {
                match crate::remote::review::submit_review(cwd, pr, event, req.data.as_deref().unwrap_or_default()) {
                    Ok(_) => send(ok(&req.id, Value::Null)),
                    Err(e) => send(fail(&req.id, e)),
                }
            }
            _ => send(fail(&req.id, "cwd, pr and event required".into())),
        },
        other => send(fail(&req.id, format!("unknown command: {other}"))),
    }
}

/// The worktree of `branch`, made as a review's when it has none, as git
/// lists it (its origin included).
fn review_worktree(repo: &str, branch: &str) -> Result<bento_review::worktrees::WorktreeInfo, String> {
    let path = bento_review::review_task::ensure_task(repo, Some(branch))?;
    let made = bento_review::worktrees::worktree_of_branch(repo, branch);
    let Some(worktree) = made else { return Err(format!("{path}: git does not list it")) };
    Ok(worktree)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one request through the dispatch and returns what it answered.
    /// A client blocks on that answer, so "answered nothing" is a hang.
    fn dispatched(body: Value) -> Vec<Value> {
        let req: Request = serde_json::from_value(body).expect("request");
        let sent = std::sync::Mutex::new(Vec::new());
        let (out, _rx) = mpsc::unbounded_channel();
        let mut tasks = Vec::new();
        dispatch(
            &req.cmd.clone(),
            &req,
            &|line: String| sent.lock().unwrap().push(serde_json::from_str(&line).unwrap()),
            &out,
            &mut tasks,
        );
        sent.into_inner().unwrap()
    }

    fn error_of(body: Value) -> String {
        let answers = dispatched(body);
        assert_eq!(answers.len(), 1, "una respuesta y solo una");
        assert_eq!(answers[0]["ok"], json!(false));
        answers[0]["error"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn every_review_command_answers_what_it_is_missing_instead_of_going_quiet() {
        // The socket client waits for the id it sent; a command that answers
        // nothing is a hung panel, not a no-op.
        for cmd in [
            "review.branches",
            "review.files",
            "review.file",
            "review.prs",
            "review.pr_diff",
            "review.ask",
            "review.run",
            "review.checkpoint_save",
            "review.checkpoint_get",
            "review.checkpoint_delete",
            "review.context",
            "review.viewed",
            "review.viewed_set",
            "review.checkpoints",
            "review.pr_submit",
            "review.worktree",
        ] {
            let error = error_of(json!({ "id": "1", "cmd": cmd }));
            assert!(error.contains("required"), "{cmd} contesta «{error}»");
        }
    }

    /// Tech Review had no way to make a branch's worktree but launching a
    /// review: every client asks the daemon for it now, and gets the one the
    /// branch already has when it has one.
    #[test]
    fn a_branch_gets_its_review_worktree_and_keeps_it() {
        let repo = std::env::temp_dir().join(format!("bento-review-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        // As git lists it (macOS's temp folder is behind a link).
        let repo = repo.canonicalize().unwrap();
        let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(&repo).output().unwrap();
        git(&["init", "-q"]);
        git(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "base"]);
        git(&["branch", "feat/look"]);
        let ask = || dispatched(json!({ "id": "1", "cmd": "review.worktree", "cwd": repo, "data": "feat/look" }));
        let first = ask();
        assert_eq!(first[0]["ok"], json!(true), "{first:?}");
        let path = first[0]["data"]["path"].as_str().unwrap().to_string();
        assert!(std::path::Path::new(&path).join(".git").exists());
        assert_eq!(ask()[0]["data"]["path"], json!(path), "the same worktree again");
        let _ = std::fs::remove_dir_all(&path);
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn an_unknown_review_command_is_named_in_the_error() {
        assert_eq!(
            error_of(json!({ "id": "1", "cmd": "review.inventado" })),
            "unknown command: review.inventado",
        );
    }

    #[test]
    fn the_answer_carries_the_id_it_was_asked_with() {
        // Answers come back over one socket shared by every request; without
        // the id the client cannot tell which is which.
        let answers = dispatched(json!({ "id": "42", "cmd": "review.branches" }));
        assert_eq!(answers[0]["id"], json!("42"));
    }
}
