use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, StatusCode},
    response::Response,
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::sync::Arc;

use super::super::{Auth, RemoteState, authorized};
use super::checkpoints::Checkpoint;

#[derive(Deserialize)]
pub struct AskQuery {
    pub cwd: Option<String>,
    pub base: Option<String>,
    pub agent: Option<String>,
    pub question: Option<String>,
    /// The review asked about; without it, the newest of the branch `base`
    /// names (none: the checked-out one).
    pub run_id: Option<String>,
}

/// Resolves the saved checkpoint for `(cwd, base)` and either resumes its
/// synthesis session (full review context) or falls back to a fresh prompt
/// built from the saved analysis text, streaming the answer through `tx`
/// chunk by chunk and finishing with a `[DONE]`/`[ERROR] ...` sentinel —
/// shared by the HTTP `/api/review/ask` handler (SSE) and the daemon's IPC
/// socket (`review.ask`, plain push events).
pub(crate) async fn ask(cwd: &str, (base, run_id): (Option<&str>, Option<&str>), agent: &str, question: &str, tx: tokio::sync::mpsc::Sender<String>) {
    // The review on screen, so its own session is the one resumed. It read
    // the plain `cwd:base` file, which no client writes any more: an old
    // review's, months old, or none.
    let Some(cp) = bento_review::checkpoints::for_question(cwd, base, run_id)
        .filter(|c: &Checkpoint| !c.content.trim().is_empty())
    else {
        let _ = tx.send("[ERROR] no hay análisis guardado para esta rama".into()).await;
        return;
    };
    // The answer goes to the client as it comes and is kept whole, to file
    // under the review once it is done: every client's conversation is saved
    // here, the same, instead of by whichever client asked.
    let (answer_tx, answer_rx) = tokio::sync::mpsc::channel::<String>(64);
    let kept = tokio::spawn(forward_keeping(answer_rx, tx.clone()));
    answer_with(&cp, cwd, agent, question, &answer_tx).await;
    drop(answer_tx);
    // Nobody waited for it: nothing to file.
    let Some(answer) = kept.await.ok().flatten() else { return };
    if !answer.trim().is_empty() {
        if let Err(reason) = bento_review::checkpoints::file_answer(&cp, question, &answer) {
            let _ = tx.send(format!("\n\n**No se guardó la respuesta:** {reason}\n")).await;
        }
    }
    let _ = tx.send("[DONE]".into()).await;
}

/// Sends each chunk on to the client and gives back all of them, the answer.
/// None when the client went away first: the chunks then stop being read,
/// which ends the agent writing them (`agents::run_collecting`).
async fn forward_keeping(mut chunks: tokio::sync::mpsc::Receiver<String>, tx: tokio::sync::mpsc::Sender<String>) -> Option<String> {
    let mut answer = String::new();
    while let Some(chunk) = chunks.recv().await {
        answer.push_str(&chunk);
        if tx.send(chunk).await.is_err() {
            return None;
        }
    }
    Some(answer)
}

/// The answer, streamed through `tx`: from the review's own session when it
/// can still be resumed, else from a prompt carrying the saved analysis —
/// and from another agent when the one asked ran out of capacity
/// (`attempts`).
async fn answer_with(cp: &Checkpoint, cwd: &str, agent: &str, question: &str, tx: &tokio::sync::mpsc::Sender<String>) {
    let session_agent = cp.session_agent.clone().unwrap_or_else(|| agent.to_string());
    // A session that is no longer on disk cannot be continued: asking it would
    // only fail, so the question goes with the saved analysis, as in the app.
    let resumable = cp.session_id.clone().and_then(|sid| {
        bento_sessions::resumable_in_place(&bento_sessions::AgentRecord::to_resume(&session_agent, Some(sid), None, cwd.to_string()))
    });
    let first_agent = if resumable.is_some() { session_agent.as_str() } else { agent };
    let prompt = bento_review::question::fresh_prompt(cp, question);
    // A fresh agent reads the branch as it was reviewed, not whatever is
    // checked out now (`bento_review::question::workspace_of`).
    let workspace = bento_review::question::workspace_of(cp);
    let fresh_cwd = workspace.as_ref().map(|w| w.path.clone()).unwrap_or_else(|| cwd.to_string());
    // Removed however the question ends, a cancelled one included.
    let _workspace = workspace.as_ref().map(|w| bento_review::worktree::ReleasedOnDrop::of(&w.path));
    let result = attempts(first_agent, resumable.as_deref(), |who, session| {
        // A resumed session already has the review: it only needs the question,
        // and it goes on where it was made.
        let (text, dir) = match session {
            Some(_) => (question.to_string(), cwd.to_string()),
            None => (prompt.clone(), fresh_cwd.clone()),
        };
        let tx = tx.clone();
        async move {
            // The client went away: no other agent is started to answer it.
            if tx.is_closed() {
                return Err("nobody is reading the answer".to_string());
            }
            bento_review::agents::run_collecting(&who, &dir, &text, session.as_deref(), true, &tx).await.map(|_| ())
        }
    })
    .await;
    // The reason goes down the same channel as the answer: without it a
    // failed ask showed nothing at all and read as the agent ignoring you.
    if let Err(reason) = result {
        let _ = tx.send(format!("\n\n**No se pudo responder:** {reason}\n")).await;
    }
}

/// Who is asked, in turn, until one answers: the review's session first when
/// there is one, then `agent` afresh, then — only when it ran out of
/// capacity — the other agents (`bento_review::failover`). `run` asks one
/// agent, with the session to resume or none; the last failure is the answer.
async fn attempts<R, Fut>(agent: &str, resume: Option<&str>, mut run: R) -> Result<(), String>
where
    R: FnMut(String, Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    if let Some(session) = resume {
        if run(agent.to_string(), Some(session.to_string())).await.is_ok() {
            return Ok(());
        }
    }
    let Err(reason) = run(agent.to_string(), None).await else { return Ok(()) };
    let mut last = reason.clone();
    for fallback in bento_review::failover::failover_agents(agent, &reason) {
        match run(fallback.to_string(), None).await {
            Ok(()) => return Ok(()),
            Err(failure) => last = failure,
        }
    }
    Err(last)
}

pub async fn ask_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Query(q): Query<AskQuery>,
) -> Response {
    if !authorized(&state, &auth) {
        return Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .body(Body::empty())
            .unwrap();
    }

    let cwd = match q.cwd.filter(|s| !s.is_empty()) {
        Some(v) => v,
        None => return bad_request("cwd requerido"),
    };
    let base = q.base.filter(|base| !base.is_empty());
    let run_id = q.run_id.filter(|run| !run.is_empty());
    let question = match q.question.filter(|s| !s.trim().is_empty()) {
        Some(v) => v,
        None => return bad_request("question requerida"),
    };
    let agent = bento_review::agents::or_default(q.agent.as_deref()).to_string();

    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    tokio::spawn(async move {
        ask(&cwd, (base.as_deref(), run_id.as_deref()), &agent, &question, tx).await;
    });

    let stream = tokio_stream::wrappers::ReceiverStream::new(rx)
        .map(|chunk| -> Result<axum::body::Bytes, std::convert::Infallible> {
            let encoded = serde_json::to_string(&chunk).unwrap_or_else(|_| "\"\"".to_string());
            Ok(axum::body::Bytes::from(format!("data: {}\n\n", encoded)))
        });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header("X-Accel-Buffering", "no")
        .body(Body::from_stream(stream))
        .unwrap()
}

fn bad_request(msg: &str) -> Response {
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .body(Body::from(msg.to_string()))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Runs `attempts` with a runner that answers from `outcomes` in turn,
    /// and says who was asked, with which session.
    async fn tried(agent: &str, resume: Option<&str>, outcomes: Vec<Result<(), String>>) -> (Result<(), String>, Vec<(String, Option<String>)>) {
        let asked = Mutex::new(Vec::new());
        let outcomes = Mutex::new(outcomes.into_iter());
        let result = attempts(agent, resume, |who, session| {
            asked.lock().unwrap().push((who, session));
            let next = outcomes.lock().unwrap().next().unwrap_or(Ok(()));
            async move { next }
        })
        .await;
        (result, asked.into_inner().unwrap())
    }

    #[tokio::test]
    async fn a_session_that_fails_is_asked_again_afresh() {
        let (result, asked) = tried("claude", Some("s1"), vec![Err("No conversation found".into()), Ok(())]).await;
        assert!(result.is_ok());
        assert_eq!(asked, [("claude".into(), Some("s1".into())), ("claude".into(), None)]);
    }

    #[tokio::test]
    async fn an_agent_out_of_capacity_hands_the_question_to_the_next() {
        let (result, asked) = tried("claude", None, vec![Err("rate limit exceeded".into()), Err("429".into()), Ok(())]).await;
        assert!(result.is_ok());
        assert_eq!(asked, [("claude".into(), None), ("codex".into(), None), ("opencode".into(), None)]);
    }

    #[tokio::test]
    async fn any_other_failure_is_the_answer() {
        let (result, asked) = tried("codex", None, vec![Err("executable not found".into())]).await;
        assert_eq!(result, Err("executable not found".into()));
        assert_eq!(asked.len(), 1);
    }

    #[tokio::test]
    async fn the_answer_reaches_the_client_as_it_comes_and_is_kept_whole() {
        let (chunks_tx, chunks_rx) = tokio::sync::mpsc::channel(8);
        let (client_tx, mut client_rx) = tokio::sync::mpsc::channel(8);
        let kept = tokio::spawn(forward_keeping(chunks_rx, client_tx));
        for chunk in ["Porque ", "sí."] {
            chunks_tx.send(chunk.to_string()).await.unwrap();
        }
        drop(chunks_tx);
        assert_eq!(kept.await.unwrap().as_deref(), Some("Porque sí."));
        assert_eq!(client_rx.recv().await.as_deref(), Some("Porque "));
        assert_eq!(client_rx.recv().await.as_deref(), Some("sí."));
    }

    /// A phone closed mid-answer: the answer stops being read, so the agent
    /// writing it is ended (`agents::run_collecting`) instead of running on,
    /// billed, for nobody. Nothing is filed for a question nobody waited for.
    #[tokio::test]
    async fn an_answer_nobody_reads_any_more_is_stopped() {
        let (chunks_tx, chunks_rx) = tokio::sync::mpsc::channel(8);
        let (client_tx, client_rx) = tokio::sync::mpsc::channel(8);
        drop(client_rx);
        let kept = tokio::spawn(forward_keeping(chunks_rx, client_tx));
        let _ = chunks_tx.send("Porque ".to_string()).await;
        let stopped = tokio::time::timeout(std::time::Duration::from_secs(2), kept).await.expect("stopped in time").unwrap();
        assert_eq!(stopped, None);
        assert!(chunks_tx.send("sí.".to_string()).await.is_err(), "the agent could go on writing");
    }
}
