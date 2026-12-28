//! The daemon's own reviews over the socket (`crate::review_runs`): launch
//! one, list them, follow one from its first line, stop it, launch it again
//! or take it off the list. Following one ends with the connection; the
//! review does not.

use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc};

use super::{fail, ok, Request};
use crate::review_runs::{self, Follow, Spec, Started};

/// The commands this file answers; the rest of `review.*` is `review.rs`'s.
pub(crate) fn handles(cmd: &str) -> bool {
    matches!(cmd, "review.start" | "review.runs" | "review.groups" | "review.forget_report" | "review.follow" | "review.cancel" | "review.relaunch" | "review.dismiss" | "review.runs_subscribe")
}

/// Those that keep sending after the answer, and so live with the connection.
pub(crate) fn streams(cmd: &str) -> bool {
    matches!(cmd, "review.follow" | "review.runs_subscribe")
}

/// The answer to launching one: which review, and for one in terminals
/// where it is (its task and terminals) or why it could not start.
pub(crate) fn started(started: &Started) -> Value {
    let info = review_runs::info(&started.id);
    let task = info.as_ref().and_then(|info| info.task.clone());
    let terminals = info.as_ref().map(|info| info.terminals.clone()).unwrap_or_default();
    let error = info.as_ref().and_then(|info| info.error.clone());
    json!({ "run_id": started.id, "fresh": started.fresh, "task": task, "terminals": terminals, "error": error })
}

pub(crate) fn dispatch(cmd: &str, req: &Request, send: &impl Fn(String), out: &mpsc::UnboundedSender<String>, review_tasks: &mut Vec<tokio::task::JoinHandle<()>>) {
    match (cmd, &req.cwd, &req.run_id) {
        ("review.start", Some(cwd), _) => {
            let spec = Spec {
                cwd: cwd.clone(),
                base: req.base_or_default(cwd),
                branch: req.branch.clone().filter(|branch| !branch.is_empty()),
                context: req.context.clone(),
                agents: req.agents.clone().unwrap_or_default(),
                in_terminal: req.in_terminal.unwrap_or(false),
            };
            send(ok(&req.id, started(&review_runs::start(spec))));
        }
        ("review.start", None, _) => send(fail(&req.id, "cwd required".into())),
        ("review.runs", cwd, _) => send(ok(&req.id, json!(review_runs::list(cwd.as_deref())))),
        ("review.groups", _, _) => send(ok(&req.id, json!(review_runs::groups()))),
        ("review.runs_subscribe", _, _) => {
            review_tasks.push(review_runs::subscribe(out.clone()));
            send(ok(&req.id, json!({})));
        }
        (_, _, None) => send(fail(&req.id, "run_id required".into())),
        ("review.follow", _, Some(id)) => match review_runs::follow(id) {
            Some(follow) => {
                send(ok(&req.id, json!({ "run_id": id })));
                review_tasks.push(tokio::spawn(forward(id.clone(), follow, out.clone())));
            }
            None => send(fail(&req.id, "no such review".into())),
        },
        ("review.cancel", _, Some(id)) => answer(req, send, review_runs::cancel(id), Value::Null),
        ("review.dismiss", _, Some(id)) => answer(req, send, review_runs::dismiss(id), Value::Null),
        ("review.forget_report", _, Some(id)) => answer(req, send, review_runs::forget_report(id), Value::Null),
        ("review.relaunch", _, Some(id)) => match review_runs::relaunch(id) {
            Some(again) => send(ok(&req.id, started(&again))),
            None => send(fail(&req.id, "no such review".into())),
        },
        _ => send(fail(&req.id, format!("unknown command: {cmd}"))),
    }
}

fn answer(req: &Request, send: &impl Fn(String), done: bool, data: Value) {
    match done {
        true => send(ok(&req.id, data)),
        false => send(fail(&req.id, "no such review, or not in that state".into())),
    }
}

/// The event a line of review `id` travels in: the one `review.run` always
/// used, now saying which review it belongs to.
fn output(id: &str, line: &str) -> String {
    json!({ "event": "review.output", "run_id": id, "data": line }).to_string()
}

/// What the review said so far, then the rest as it comes, then its end.
/// Stops as soon as the client is gone: only the following ends.
async fn forward(id: String, follow: Follow, out: mpsc::UnboundedSender<String>) {
    for line in &follow.replay {
        let is_end = line == bento_review::stream::DONE;
        if is_end {
            continue;
        }
        if out.send(output(&id, line)).is_err() {
            return;
        }
    }
    if let Some(mut live) = follow.live {
        loop {
            let line = match live.recv().await {
                Ok(line) => line,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            };
            if line == bento_review::stream::DONE {
                continue;
            }
            if out.send(output(&id, &line)).is_err() {
                return;
            }
        }
    }
    let _ = out.send(json!({ "event": "review.done", "run_id": id }).to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines_say_which_review_they_belong_to_in_the_envelope_clients_read() {
        let line = output("17", "[BATCH:1/2:claude:todo]");
        assert!(line.contains("\"run_id\":\"17\""));
        assert!(matches!(bento_review::stream::parse_ipc_line(&line), bento_review::stream::IpcLine::Stream(bento_review::stream::StreamLine::Batch { .. })));
    }

    #[tokio::test]
    async fn a_follower_hears_what_was_said_then_the_end_without_the_marker() {
        let (out, mut heard) = mpsc::unbounded_channel();
        let follow = Follow { replay: vec!["[RUN:5]".into(), "texto".into(), bento_review::stream::DONE.into()], live: None };
        forward("5".into(), follow, out).await;
        let mut lines = Vec::new();
        while let Ok(line) = heard.try_recv() {
            lines.push(line);
        }
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[2].contains("review.done") && lines[2].contains("\"5\""));
    }

    #[test]
    fn following_and_listening_live_with_the_connection() {
        assert!(streams("review.follow") && streams("review.runs_subscribe"));
        assert!(!streams("review.start"));
        assert!(handles("review.cancel") && !handles("review.run"));
    }
}
