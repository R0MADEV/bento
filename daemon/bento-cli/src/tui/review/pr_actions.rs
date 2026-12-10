//! The pull request side of the panel: loading one, and the two things you can
//! do to it from here — leave a comment and submit a review. Split out of

use serde_json::{json, Value};

use super::format::{format_checks, format_pr_comments, format_review_comments};
use super::ReviewState;
use crate::i18n::{t, tf};

impl ReviewState {
    /// Opens a PR: the file list is already on its branch, so here
    /// we only fetch what the diff doesn't tell —checks, comments— and it goes
    /// to the drawer, which is where long text is read. The diff isn't duplicated:
    /// it's read in the list, with its expanders and its two columns, as on the
    /// desktop.
    /// Fetches what a PR brings besides the diff. The three calls go together and
    /// outside the loop: they hit the network, and in series they took six seconds
    /// with the panel neither redrawing nor responding to a key.
    pub(super) fn request_pr_detail(&mut self, pr: u64) {
        self.shows_review = false;
        self.begin_request();
        let (tx, cwd) = (self.work_tx.clone(), self.cwd.clone());
        tokio::spawn(async move {
            let ask = |cmd: &str| json!({ "id": "1", "cmd": cmd, "cwd": cwd, "pr": pr });
            let (comments, checks, inline, threads) = tokio::join!(
                crate::request_data(ask("review.pr_comments")),
                crate::request_data(ask("review.pr_checks")),
                crate::request_data(ask("review.pr_review_comments")),
                crate::request_data(ask("review.pr_threads")),
            );
            let inline = inline.ok();
            let checks = checks.ok();
            let _ = tx.send(super::Fetched::PrDetail {
                pr,
                ci: super::format::checks_badge(checks.as_ref().unwrap_or(&Value::Null)),
                checks: checks.map(|v| format_checks(&v)).unwrap_or_default(),
                inline: inline.as_ref().map(format_review_comments).unwrap_or_default(),
                comments: comments.ok().map(|v| format_pr_comments(&v)).unwrap_or_default(),
                raw: inline.and_then(|v| v.as_array().cloned()).unwrap_or_default(),
                threads: threads.ok().unwrap_or(Value::Null),
            });
        });
    }

    /// The band under the files: which PR it is and how its CI is doing. The
    /// long stuff —checks one by one, comments— stays in the drawer, for
    /// whoever opens it.
    #[cfg(test)]
    pub(super) fn pr_strip_for_test(&self, pr: u64, ci: &str) -> String {
        self.pr_strip(pr, ci)
    }

    /// The PR's line under the files: its title and how its CI goes (`ci`).
    pub(super) fn pr_strip(&self, pr: u64, ci: &str) -> String {
        let title = self
            .prs
            .iter()
            .find(|p| p.get("number").and_then(Value::as_u64) == Some(pr))
            .and_then(|p| p.get("title").and_then(Value::as_str))
            .unwrap_or("");
        match self.missing_branch() {
            Some(branch) => tf("PR #{pr}: {title} · {branch} no está en tu copia: haz `git fetch`", &[("pr", &pr.to_string()), ("title", &title.to_string()), ("branch", &branch.to_string())]),
            None => format!("PR #{pr}: {title} · {ci}"),
        }
    }

    /// Replies to the marked comment. The thread used to be followed on GitHub
    /// because here comments could only be posted and read.
    pub(super) async fn submit_comment_reply(&mut self, id: u64) {
        let body = std::mem::take(&mut self.input);
        let Some(pr) = self.current_pr else { return };
        let req = json!({
            "id": "1", "cmd": "review.pr_review_comment_reply", "cwd": self.cwd,
            "pr": pr, "comment_id": id, "data": body,
        });
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => t("respuesta enviada").to_string(),
            Err(error) => tf("no se pudo responder: {error}", &[("error", &error)]),
        };
        self.reload_inline_comments().await;
    }

    /// Opens the edit of the marked comment, with what it said inside:
    /// starting from scratch to fix a word isn't editing.
    pub(super) fn start_comment_edit(&mut self) {
        let Some(id) = self.selected_comment() else { return };
        let body = self
            .inline_comments
            .iter()
            .find(|c| c.get("id").and_then(Value::as_u64) == Some(id))
            .and_then(|c| c.get("body").and_then(Value::as_str))
            .unwrap_or_default();
        self.input = body.to_string();
        self.input_purpose = Some(super::InputPurpose::CommentEdit(id));
    }

    /// Saves the edit.
    pub(super) async fn submit_comment_edit(&mut self, id: u64) {
        let body = std::mem::take(&mut self.input);
        let Some(pr) = self.current_pr else { return };
        let req = json!({
            "id": "1", "cmd": "review.pr_review_comment_update", "cwd": self.cwd,
            "pr": pr, "comment_id": id, "data": body,
        });
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => t("comentario corregido").to_string(),
            Err(error) => tf("no se pudo corregir: {error}", &[("error", &error)]),
        };
        self.reload_inline_comments().await;
    }

    /// Withdraws the marked comment.
    pub(super) async fn delete_selected_comment(&mut self) {
        let (Some(pr), Some(id)) = (self.current_pr, self.selected_comment()) else { return };
        let req = json!({
            "id": "1", "cmd": "review.pr_review_comment_delete", "cwd": self.cwd,
            "pr": pr, "comment_id": id,
        });
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => t("comentario borrado").to_string(),
            Err(error) => tf("no se pudo borrar: {error}", &[("error", &error)]),
        };
        self.reload_inline_comments().await;
    }

    /// Fetches them again: what was just written or withdrawn has to show
    /// in the diff without reopening the PR.
    async fn reload_inline_comments(&mut self) {
        let Some(pr) = self.current_pr else { return };
        let req = json!({ "id": "1", "cmd": "review.pr_review_comments", "cwd": self.cwd, "pr": pr });
        self.inline_comments = crate::request_data(req)
            .await
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
    }

    /// Resolves the marked comment's thread on GitHub, or reopens it. It's the
    /// whole conversation that gets resolved, not the single comment, and the
    /// whole team sees the mark.
    pub(super) async fn toggle_resolved(&mut self, id: u64) {
        let Some(pr) = self.current_pr else { return };
        let resolved = !self.is_resolved(id);
        self.pr_status = match resolved {
            true => t("resolviendo la conversación…").to_string(),
            false => t("reabriendo la conversación…").to_string(),
        };
        let req = json!({
            "id": "1", "cmd": "review.pr_thread_resolve", "cwd": self.cwd,
            "pr": pr, "comment_id": id, "resolved": resolved,
        });
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => match resolved {
                true => t("conversación resuelta").to_string(),
                false => t("conversación reabierta").to_string(),
            },
            Err(error) => tf("no se pudo: {error}", &[("error", &error)]),
        };
        self.reload_threads().await;
    }

    /// Rereads the threads: what was just resolved has to show without
    /// reopening the PR.
    async fn reload_threads(&mut self) {
        let Some(pr) = self.current_pr else { return };
        let req = json!({ "id": "1", "cmd": "review.pr_threads", "cwd": self.cwd, "pr": pr });
        if let Ok(threads) = crate::request_data(req).await {
            self.threads = threads;
        }
    }

    /// Jumps to the next comment, or the previous one. Wraps around at
    /// the end, which is what's expected of "the next one".
    ///
    /// Files with comments are expanded first: collapsed, their
    /// comments aren't rows to jump to.
    pub(super) async fn jump_to_comment(&mut self, forward: bool) {
        let with_comments = super::format::paths(&self.inline_comments);
        for path in with_comments {
            if !self.is_expanded(&path) {
                self.toggle_file(path).await;
            }
        }
        let rows = self.comment_rows();
        if rows.is_empty() {
            self.pr_status = t("este PR no tiene comentarios en líneas").into();
            return;
        }
        let at = self.files_selected;
        let next = match forward {
            true => rows.iter().find(|row| **row > at).or_else(|| rows.first()),
            false => rows.iter().rev().find(|row| **row < at).or_else(|| rows.last()),
        };
        if let Some(row) = next {
            self.files_selected = *row;
            self.drag_anchor = None;
        }
    }

    /// Puts the marked file's diff, or its path, on the clipboard. These are
    /// the two buttons the desktop has on the file row.
    pub(super) fn copy_from_file(&mut self, what: super::Copy) {
        let Some(path) = self.selected_path() else { return };
        let text = match what {
            super::Copy::Path => Some(path.clone()),
            super::Copy::Diff => self.expanded.get(&path).cloned(),
        };
        let Some(text) = text else {
            self.pr_status = t("despliega el fichero (Enter) para copiar su diff").into();
            return;
        };
        self.pr_status = match super::copy_to_clipboard(&text) {
            true => match what {
                super::Copy::Path => tf("copiado: {path}", &[("path", &path)]),
                super::Copy::Diff => tf("copiado el diff de {path}", &[("path", &path)]),
            },
            false => t("no se pudo copiar: el terminal no lo admite").to_string(),
        };
    }

    /// Opens the marked file in the editor, the same one the desktop opens.
    pub(super) fn open_in_editor(&mut self) {
        let Some(path) = self.selected_path() else { return };
        let full = format!("{}/{path}", self.cwd);
        self.pr_status = match bento_core::editor::open(&full) {
            Ok(()) => tf("abriendo {path}", &[("path", &path)]),
            Err(error) => tf("no se pudo abrir: {error}", &[("error", &error)]),
        };
    }

    /// The git branch to compare a PR against.
    pub(super) fn pr_branch(&self, head_ref: &str) -> String {
        bento_review::branches::branch_for(&self.branches, head_ref)
    }

    /// What's still to be fetched, if anything. A PR opened after your
    /// last fetch has no branch to compare: the list comes out empty and it looks
    /// like the PR changes nothing. The warning goes in the PR band and not the
    /// rail, because refreshing the list clears the rail's.
    fn missing_branch(&self) -> Option<&str> {
        let branch = self.branch.as_deref()?;
        let listed = self.branches.iter().any(|b| b == branch);
        (!listed).then_some(branch)
    }

    /// Which PR you're reading, using what the list already brings.
    pub(super) fn pr_header(&self, pr: u64) -> String {
        let Some(entry) = self.prs.iter().find(|p| p.get("number").and_then(Value::as_u64) == Some(pr)) else {
            return format!("# PR #{pr}\n");
        };
        let field = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let author = bento_review::pr::author_login(entry).unwrap_or("?");
        format!(
            "# #{pr} {}\n\n{} → {} · @{author}\n{}\n",
            field("title"), field("headRefName"), field("baseRefName"), field("url"),
        )
    }

    /// Opens the box to comment on the marked line. With the filter on it
    /// can't: the view's rows are no longer the diff's, and the comment
    /// would end up on another line.
    pub(super) fn start_inline_comment(&mut self) {
        if !self.file_search.is_empty() {
            self.pr_status = t("quita la búsqueda (F3) para comentar una línea").into();
            return;
        }
        if self.current_pr.is_none() {
            self.pr_status = t("abre antes el PR (p) para comentar en él").into();
            return;
        }
        let Some(path) = self.selected_path() else { return };
        // The marked row may be the file's, and then there's no line to
        // anchor the comment to.
        match self.selected_diff_line() {
            Some(line) => {
                self.current_file = Some(path);
                self.input_purpose = Some(super::InputPurpose::InlineComment(line));
                self.input.clear();
                self.pr_status = match self.comment_range() {
                    Some((first, last)) => tf("comentando las líneas {first}-{last}", &[("first", &first), ("last", &last)]),
                    None => tf("comentando la línea {line}", &[("line", &line)]),
                };
            }
            None => self.pr_status = t("marca una línea del diff (Enter abre el fichero)").into(),
        }
    }

    /// Opens the comment on the whole file: what doesn't belong to any
    /// particular line.
    pub(super) fn start_file_comment(&mut self) {
        if self.current_pr.is_none() {
            self.pr_status = t("abre antes el PR (p) para comentar en él").into();
            return;
        }
        let Some(path) = self.selected_path() else { return };
        self.pr_status = tf("comentando el fichero {path}", &[("path", &path)]);
        self.current_file = Some(path);
        self.input_purpose = Some(super::InputPurpose::FileComment);
        self.input.clear();
    }

    /// Sends it to the PR conversation headed by the path, which is where
    /// the desktop puts it: GitHub has no file comments.
    pub(super) async fn submit_file_comment(&mut self) {
        let body = std::mem::take(&mut self.input);
        let (Some(pr), Some(path)) = (self.current_pr, self.current_file.clone()) else { return };
        if body.trim().is_empty() {
            return;
        }
        let req = json!({
            "id": "1", "cmd": "review.pr_comment_add", "cwd": self.cwd, "pr": pr,
            "data": bento_review::pr::file_comment_body(&path, &body),
        });
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => tf("comentario puesto en {path}", &[("path", &path)]),
            Err(error) => tf("no se pudo comentar: {error}", &[("error", &error)]),
        };
    }

    /// Sends the comment to the marked line, anchored to the PR's last commit
    /// as in every client (`bento_review::pr_comment`).
    pub(super) async fn submit_inline_comment(&mut self, line: u64) {
        let body = std::mem::take(&mut self.input);
        let (Some(pr), Some(path)) = (self.current_pr, self.current_file.clone()) else {
            self.pr_status = t("no hay PR o fichero abierto").into();
            return;
        };
        let mut req = json!({
            "id": "1", "cmd": "review.pr_inline_comment", "cwd": self.cwd,
            "pr": pr, "path": path, "line": line, "data": body,
        });
        // With several lines selected, the comment spans the whole
        // block, like the one left by dragging on GitHub.
        let range = self.comment_range();
        if let Some((first, _)) = range {
            req["start_line"] = json!(first);
        }
        let done = match range {
            Some((first, last)) => tf("comentario puesto en las líneas {first}-{last}", &[("first", &first), ("last", &last)]),
            None => tf("comentario puesto en la línea {line}", &[("line", &line)]),
        };
        self.pr_status = match crate::request_data(req).await {
            Ok(_) => done,
            Err(error) => tf("no se pudo comentar: {error}", &[("error", &error)]),
        };
        self.drag_anchor = None;
    }

    pub(super) async fn submit_pr_comment(&mut self) {
        let Some(pr) = self.current_pr else { return };
        let body = std::mem::take(&mut self.input);
        if body.trim().is_empty() {
            return;
        }
        let result = crate::request_data(json!({
            "id": "1", "cmd": "review.pr_comment_add", "cwd": self.cwd, "pr": pr, "data": body,
        })).await;
        self.pr_status = match result {
            Ok(_) => t("comentario agregado").to_string(),
            Err(e) => format!("error: {e}"),
        };
        self.request_pr_detail(pr);
    }

    pub(super) async fn submit_pr_review(&mut self, event: &str) {
        let Some(pr) = self.current_pr else { return };
        let body = std::mem::take(&mut self.input);
        let mut req = json!({ "id": "1", "cmd": "review.pr_submit", "cwd": self.cwd, "pr": pr, "event": event });
        if !body.trim().is_empty() {
            req["data"] = json!(body);
        }
        let result = crate::request_data(req).await;
        self.pr_status = match result {
            Ok(_) => tf("review enviada ({event})", &[("event", &event)]),
            Err(e) => format!("error: {e}"),
        };
        self.request_pr_detail(pr);
    }
}
