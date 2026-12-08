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
    let answer = kept.await.unwrap_or_default();
    if !answer.trim().is_empty() {
        if let Err(reason) = bento_review::checkpoints::file_answer(&cp, question, &answer) {
            let _ = tx.send(format!("\n\n**No se guardó la respuesta:** {reason}\n")).await;
        }
    }
    let _ = tx.send("[DONE]".into()).await;
}

/// Sends each chunk on to the client and gives back all of them, the answer.
async fn forward_keeping(mut chunks: tokio::sync::mpsc::Receiver<String>, tx: tokio::sync::mpsc::Sender<String>) -> String {
    let mut answer = String::new();
    while let Some(chunk) = chunks.recv().await {
        answer.push_str(&chunk);
        let _ = tx.send(chunk).await;
    }
    answer
}

/// The answer, streamed through `tx`: from the review's own session when it
/// can still be resumed, else from a prompt carrying the saved analysis.
async fn answer_with(cp: &Checkpoint, cwd: &str, agent: &str, question: &str, tx: &tokio::sync::mpsc::Sender<String>) {
    let base = cp.branch.as_deref().unwrap_or(&cp.base);
    let review_content = cp.content.clone();
    let session_id = cp.session_id.clone();
    let session_agent = cp.session_agent.clone().unwrap_or_else(|| agent.to_string());

    // A session that is no longer on disk cannot be continued: asking it would
    // only fail, so the question falls back to the saved analysis, as in the app.
    let resumable = session_id.and_then(|sid| {
        bento_sessions::resumable_in_place(&bento_sessions::AgentRecord::to_resume(&session_agent, Some(sid), None, cwd.to_string()))
    });
    if let Some(sid) = resumable {
        // Resume the actual synthesis session — it already has full review context
        resume_agent(&session_agent, cwd, &sid, question, tx).await;
    } else {
        // Fallback: build prompt with review context (no session to resume)
        let project = std::path::Path::new(cwd)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| cwd.to_string());
        let prompt = format!(
            "Eres un revisor de código experto. Acabas de analizar el diff del proyecto \"{project}\" \
            desde la rama \"{base}\". Tu análisis previo fue:\n\n\
            <analisis_previo>\n{review_content}\n</analisis_previo>\n\n\
            El desarrollador tiene la siguiente pregunta. Responde en español, de forma concisa y técnica.\n\n\
            Pregunta: {question}"
        );
        // The reason goes down the same channel as the answer: without it a
        // failed ask showed nothing at all and read as the agent ignoring you.
        if let Err(reason) = bento_review::agents::run_collecting(agent, cwd, &prompt, None, true, tx).await {
            let _ = tx.send(format!("\n\n**No se pudo responder:** {reason}\n")).await;
        }
    }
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
    let agent = match q.agent.as_deref() {
        Some("opencode") => "opencode",
        Some("codex") => "codex",
        _ => "claude",
    }.to_string();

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

/// Continues the saved review session with a follow-up question. Read-only,
/// like the review itself.
async fn resume_agent(
    agent: &str,
    cwd: &str,
    session_id: &str,
    question: &str,
    tx: &tokio::sync::mpsc::Sender<String>,
) {
    if let Err(reason) = bento_review::agents::run_collecting(agent, cwd, question, Some(session_id), true, tx).await {
        let _ = tx.send(format!("\n\n**No se pudo responder:** {reason}\n")).await;
    }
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

    #[tokio::test]
    async fn the_answer_reaches_the_client_as_it_comes_and_is_kept_whole() {
        let (chunks_tx, chunks_rx) = tokio::sync::mpsc::channel(8);
        let (client_tx, mut client_rx) = tokio::sync::mpsc::channel(8);
        let kept = tokio::spawn(forward_keeping(chunks_rx, client_tx));
        for chunk in ["Porque ", "sí."] {
            chunks_tx.send(chunk.to_string()).await.unwrap();
        }
        drop(chunks_tx);
        assert_eq!(kept.await.unwrap(), "Porque sí.");
        assert_eq!(client_rx.recv().await.as_deref(), Some("Porque "));
        assert_eq!(client_rx.recv().await.as_deref(), Some("sí."));
    }
}
