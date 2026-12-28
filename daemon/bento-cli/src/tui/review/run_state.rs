//! Running a review: starting it, following the daemon's stream, stopping it,
//! and filing what it produced. Split out of `mod.rs`, which had grown past

use serde_json::{json, Value};

use bento_review::stream::StreamLine;

use super::{ReviewEvent, ReviewState};
use crate::review_stream;
use crate::i18n::t;

impl ReviewState {
    pub(super) fn start_run(&mut self) {
        self.filed = Some((self.base.clone(), self.branch.clone()));
        self.output.clear();
        self.has_document = false;
        self.session_id = None;
        self.session_agent = None;
        let agents = self.review_agents();
        // In terminals of the branch's task, as a task's agents work: the
        // review goes on there as a conversation, a fix included.
        let mut body = json!({
            "id": "1", "cmd": "review.start", "cwd": self.cwd, "base": self.base,
            "context": self.context_to_send(), "agents": agents, "in_terminal": true,
        });
        if let Some(branch) = &self.branch {
            body["branch"] = json!(branch);
        }
        self.context_sent();
        self.launch(body);
    }

    /// What a question about the review on screen sends: its run, and the
    /// branch it reviewed. The daemon files the answer under it.
    pub(super) fn ask_body(&self, question: &str) -> Value {
        let reviewed = self.filed.as_ref().and_then(|(_, branch)| branch.clone()).or_else(|| self.branch.clone());
        json!({
            "id": "1", "cmd": "review.ask", "cwd": self.cwd, "base": reviewed,
            "agent": self.agent, "question": question, "run_id": self.run_id,
        })
    }

    pub(super) fn start_ask(&mut self) {
        let question = std::mem::take(&mut self.input);
        // Shown as the daemon keeps it, the answer streaming in after it.
        self.output = bento_review::checkpoints::with_answer(&self.output, &question, "");
        let body = self.ask_body(&question);
        self.begin_stream(body, false);
    }

    pub(super) fn begin_stream(&mut self, body: Value, is_run: bool) {
        self.begin_with(review_stream::spawn_review_stream(body), is_run);
    }

    fn begin_with(&mut self, (rx, task): (tokio::sync::mpsc::UnboundedReceiver<ReviewEvent>, tokio::task::JoinHandle<()>), is_run: bool) {
        // Only the following ends: the review is the daemon's, and goes on.
        if let Some(previous) = self.stream_task.take() {
            previous.abort();
        }
        self.stream_rx = Some(rx);
        self.stream_task = Some(task);
        self.running = true;
        self.shows_review = true;
        self.is_run_stream = is_run;
        self.last_progress.clear();
        // A question shows the end, where it and its answer go; a run starts
        // a report, read from its top.
        self.scroll = if is_run { 0 } else { crate::tui::drawer::FOLLOW };
        // A run is named by the daemon, which files it (`[RUN:…]`); a
        // question keeps its review's, which is how it names the review it
        // is about.
        if is_run {
            self.run_id = None;
        }
        // Stays in Browse: the report goes to the drawer beside the files
        // rather than replacing the panel, so the rail and the file list are
        // still there while it runs.
        self.open_drawer();
    }

    pub(in crate::tui) fn handle_stream_event(&mut self, event: ReviewEvent) {
        match event {
            ReviewEvent::Content(text) => self.output.push_str(&text),
            ReviewEvent::Marker(marker) => self.marker(marker),
            // The engine's own document, header and all. What the chunks
            // built was this app's version of the same review. The daemon
            // files it; this only shows it.
            ReviewEvent::Document(document) => {
                self.output = document;
                self.scroll = 0;
                self.has_document = true;
            }
            ReviewEvent::Done => {
                self.running = false;
                self.stream_rx = None;
                self.stream_task = None;
            }
        }
    }

    /// A marker of the stream, typed by the shared crate.
    fn marker(&mut self, marker: StreamLine) {
        match &marker {
            StreamLine::Run(id) => self.run_id = Some(id.clone()),
            // So asking about the review goes on with the session that made it.
            StreamLine::Session { agent, id } => {
                self.session_agent = Some(agent.clone());
                self.session_id = Some(id.clone());
            }
            // A failure is the answer, not progress: kept in the report so it
            // is still on screen once the run stops.
            StreamLine::Error(reason) => self.output.push_str(&format!("\n\n**{}** {reason}\n", t("La review falló:"))),
            _ => {}
        }
        // A multi-agent run streams every report into one buffer: where one
        // pass ends and the next begins is a heading, not a dropped line.
        if let Some(heading) = stage_heading(&marker) {
            self.output.push_str(&heading);
        }
        if let Some(progress) = progress_of(&marker) {
            self.last_progress = progress;
        }
    }
}

/// The heading a stage opens with, or none when there is nothing to tell
/// apart: a single pass has no other report.
pub(super) fn stage_heading(marker: &StreamLine) -> Option<String> {
    match marker {
        // Same wording as the desktop panel's own label.
        StreamLine::Synthesis => Some(format!("\n\n---\n\n# {}\n\n", t("Síntesis final"))),
        // The engine's label already says whether this is an agent's pass or
        // a slice of the diff, so it is repeated verbatim rather than reworded.
        StreamLine::Batch { total, label, .. } if *total > 1 => Some(format!("\n\n---\n\n# {label}\n\n")),
        _ => None,
    }
}

/// What the drawer's title says is going on.
fn progress_of(marker: &StreamLine) -> Option<String> {
    match marker {
        StreamLine::Batch { label, .. } => Some(label.clone()),
        StreamLine::Synthesis => Some(t("Síntesis final").into()),
        StreamLine::Tool(tool) => Some(tool.clone()),
        StreamLine::Error(reason) => Some(format!("error: {reason}")),
        _ => None,
    }
}

impl ReviewState {
    /// Stops the review shown. The daemon owns it, so it is asked to: the
    /// stream goes on until its agents have stopped, and ends it. A question
    /// (which is not one of the daemon's reviews) is just no longer followed.
    pub(super) fn cancel_run(&mut self) {
        let shown_run = self.run_id.clone().filter(|_| self.is_run_stream);
        if let Some(id) = shown_run {
            tokio::spawn(async move {
                let _ = crate::request_data(json!({ "id": "1", "cmd": "review.cancel", "run_id": id })).await;
            });
            self.last_progress = t("parando…").into();
            return;
        }
        if let Some(task) = self.stream_task.take() {
            task.abort();
        }
        self.stream_rx = None;
        self.running = false;
        self.output.push_str(&format!("\n\n*({})*\n", t("cancelado")));
    }

    /// What the rail's action button does, which depends on what the button
    /// currently says: starting a second run from a button labelled "Parar"
    /// duplicates the work and the billing.
    pub(in crate::tui) fn toggle_run(&mut self) {
        if self.running {
            self.cancel_run();
            return;
        }
        self.start_run();
    }

    /// The agents this run should use, as the daemon's comma-separated list.
    /// Without compare it is just the primary; with it, every extra pass that
    /// is set — repeats included, since asking one agent for several passes
    /// is a deliberate choice and not a mistake to correct.
    pub(super) fn review_agents(&self) -> String {
        self.run_agents().join(",")
    }

    /// The primary agent, then — only with compare on — each extra pass set.
    pub(super) fn run_agents(&self) -> Vec<&str> {
        let mut agents = vec![self.agent.as_str()];
        if !self.compare {
            return agents;
        }
        for extra in [&self.secondary, &self.tertiary] {
            let Some(agent) = extra else { continue };
            agents.push(agent);
        }
        agents
    }
}
