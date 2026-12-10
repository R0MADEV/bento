//! The Jira tab wired into the panel, as the app's Jira panel has it: the
//! accounts down the rail, a board in the pane, and the actions on its cards
//! (move, comment, edit, estimate, open) and on the board (pick it, search,
//! filter by person, create). What is read and done is `bento_jira`'s; the
//! state and its background calls are `jira_state`'s; the board's drawing and
//! keys are `jira_board_tab`'s. Apart from `panels.rs` to keep it in budget.

use crossterm::event::{EventStream, KeyCode};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use super::jira_form;
use super::jira_state::{Arrival, Ask, Choices, Focus, JiraEdit, JiraState, Picker, Source};
use super::{editor, Panel};
use crate::i18n::{t, tf};
use crate::tui::{delete_task::{self, Answer}, listing};

/// Where the account's issues come from on opening it: its last board, or
/// mine. Kept in the core (`bento_jira::choice`), shared with the app and the
/// phone.
fn source_of(account_id: &str) -> Source {
    bento_jira::choice::board(account_id).map_or(Source::Mine, Source::Board)
}

/// The tab's state on opening: the saved accounts, on the one used last and
/// its last board.
pub(super) fn opened_state() -> JiraState {
    let mut state = JiraState::new(bento_jira::account::list().unwrap_or_default());
    let mut ids = Vec::new();
    for account in &state.accounts {
        ids.push(account.id.as_str());
    }
    // Which one is the core's (`bento_jira::choice::opening`), as for every client.
    let opening = bento_jira::choice::opening(&ids).map(str::to_string);
    state.account = opening.and_then(|id| state.accounts.iter().position(|a| a.id == id)).unwrap_or(0);
    if let Some(account) = state.active() {
        state.source = source_of(&account.id);
    }
    state
}

impl Panel {
    /// The rail again: the accounts, on the one in use.
    pub(super) fn jira_rebuild(&mut self) {
        let Some(jira) = &self.jira else { return };
        self.entries = jira.rail();
        self.browser.selected = jira.account.min(self.entries.len().saturating_sub(1));
    }

    /// Reads the board when due. True on the Jira tab.
    pub(super) fn jira_refresh(&mut self, force: bool) -> bool {
        let Some(jira) = &self.jira else { return false };
        if self.entries.len() != jira.accounts.len() {
            self.jira_rebuild();
        }
        let Some(jira) = &mut self.jira else { return false };
        if jira.due(force) {
            jira.fetch();
            jira.fetch_me();
        }
        true
    }

    /// The account picked on the rail comes into use. True on the Jira tab.
    pub(super) fn jira_detail(&mut self) -> bool {
        let Some(jira) = &self.jira else { return false };
        let picked = self.browser.selected;
        let is_other = picked != jira.account && picked < jira.accounts.len();
        if is_other {
            let id = jira.accounts[picked].id.clone();
            self.jira_accounts_changed(Ok(Some(id)));
        }
        true
    }

    /// The issues now come from elsewhere: read them, from the first card.
    pub(super) fn jira_new_source(&mut self, source: Source) {
        let Some(jira) = &mut self.jira else { return };
        // Best effort: a choice not kept only means the next run opens elsewhere.
        if let Some(account) = jira.active() {
            let kept = match &source {
                Source::Board(board) => Some(Some(board)),
                Source::Mine => Some(None),
                Source::Jql(_) => None,
            };
            if let Some(board) = kept {
                let _ = bento_jira::choice::choose(&account.id, board);
            }
        }
        jira.source = source;
        jira.cursor = (0, 0);
        jira.focus = Focus::Board;
        jira.fetch();
        jira.fetch_me();
    }

    /// Opens the picked card over the board: what the board knows now, the
    /// rest when Jira answers.
    pub(super) fn jira_open_issue(&mut self) {
        let Some(jira) = &mut self.jira else { return };
        jira.viewing = None;
        let Some(issue) = jira.picked() else { return };
        self.jira_show(issue);
    }

    /// Opens `issue` in the pane, from the board or from another issue.
    fn jira_show(&mut self, issue: bento_jira::issue::Issue) {
        let Some(jira) = &mut self.jira else { return };
        jira.focus = Focus::Issue;
        jira.opened = None;
        jira.open(&issue);
        self.detail = listing::jira::waiting_lines(&issue, t("Cargando…"));
        self.browser.scroll = 0;
    }

    /// What Jira sent back, applied.
    pub(super) async fn jira_arrived(&mut self, arrival: Arrival) {
        let Some(jira) = &mut self.jira else { return };
        let picked = jira.shown();
        match arrival {
            Arrival::Issues { turn, result } => self.status = jira.issues_arrived(turn, result).unwrap_or_default(),
            Arrival::Opened { key, result } => {
                let is_shown = jira.focus == Focus::Issue && picked.as_ref().is_some_and(|issue| issue.key == key);
                let Some(issue) = picked.filter(|_| is_shown) else { return };
                self.detail = match result.as_ref() {
                    Ok(opened) => listing::jira::detail_lines(&issue, &opened.detail, &opened.comments, &opened.transitions),
                    Err(error) => listing::jira::waiting_lines(&issue, &tf("No se pudo abrir: {error}", &[("error", &error)])),
                };
                jira.opened = Some((key, result));
            }
            Arrival::Me(result) => match result {
                Ok(me) => jira.me = Some(me.account_id),
                Err(error) => self.status = error,
            },
            Arrival::Moves { key, result } => match (result, &mut jira.picker) {
                (Ok(found), Some(Picker { choices: Choices::Moves { key: asked, transitions }, .. })) if *asked == key => *transitions = Some(found),
                (Err(error), picker) => {
                    *picker = None;
                    self.status = error;
                }
                _ => {}
            },
            Arrival::Boards { filter, result } => match (result, &mut jira.picker) {
                (Ok(found), Some(picker)) if filter.is_empty() || filter == picker.filter => picker.add_boards(found),
                (Err(error), picker) => {
                    // Nothing will come to pick from: the picker goes, the reason shows.
                    *picker = None;
                    self.status = error;
                }
                _ => {}
            },
            Arrival::Done { result, reload } => {
                match result {
                    Ok(word) => self.notice = word,
                    Err(error) => self.status = error,
                }
                if reload {
                    jira.fetch();
                }
                let reopen = jira.shown().filter(|_| jira.focus == Focus::Issue);
                if let Some(issue) = reopen {
                    self.jira_show(issue);
                }
            }
        }
    }

    /// The rail's foot: the question being answered, or the way to a new account.
    pub(super) fn jira_footer(&self) -> Option<Vec<Line<'static>>> {
        let jira = self.jira.as_ref()?;
        let dim = Style::new().fg(Color::DarkGray);
        let Some((ask, typed)) = &jira.ask else {
            return Some(vec![Line::raw(""), Line::from(Span::styled(t("+ Añadir cuenta… (a)"), dim))]);
        };
        let label = match ask {
            Ask::DeleteAccount(id) => return Some(delete_task::question(t("¿Eliminar la cuenta?"), id.clone(), Vec::new())),
            Ask::Jql => return Some(Vec::new()),
            Ask::Estimate(key) => tf("Estimación de {key} (p. ej. 2h, 1d):", &[("key", key)]),
            Ask::Site => t("Sitio (https://empresa.atlassian.net):").to_string(),
            Ask::Email { .. } => t("Email de la cuenta:").to_string(),
            Ask::Token { .. } => t("API token:").to_string(),
        };
        // The token is a secret: it is not shown while typed.
        let shown = if matches!(ask, Ask::Token { .. }) { "•".repeat(typed.chars().count()) } else { typed.clone() };
        Some(vec![Line::from(Span::styled(label, dim)), Line::raw(format!("{shown}▏"))])
    }

    /// The pane while a picker is open.
    pub(super) fn jira_picker_lines(&self) -> Option<Vec<Line<'static>>> {
        let picker = self.jira.as_ref()?.picker.as_ref()?;
        let title = match &picker.choices {
            Choices::Boards(None) | Choices::Moves { transitions: None, .. } => t("Cargando…"),
            Choices::Boards(_) => t("Tableros (escribe para buscar)"),
            Choices::Moves { .. } => t("Mover a"),
            Choices::People(_) => t("Filtrar por persona"),
            Choices::Related(_) => t("Relacionadas"),
        };
        let rows: Vec<String> = picker.rows().into_iter().map(|(_, label)| label).collect();
        Some(listing::jira::picker_lines(title, &picker.filter, &rows, picker.selected))
    }

    /// An action of the tab, on the board or on the card picked. True when
    /// `code` was one.
    pub(super) fn jira_action(&mut self, code: KeyCode) -> bool {
        let Some(jira) = &mut self.jira else { return false };
        let picked = if jira.focus == Focus::Issue { jira.shown() } else { jira.picked() };
        let opened_moves = jira.opened.as_ref().filter(|(key, _)| picked.as_ref().is_some_and(|i| &i.key == key)).and_then(|(_, o)| o.as_ref().as_ref().ok()).map(|o| o.transitions.clone());
        match (code, picked) {
            (KeyCode::Char('a'), _) => jira.ask = Some((Ask::Site, String::new())),
            (KeyCode::Char('d'), _) if jira.focus == Focus::Accounts => {
                let Some(account) = jira.active() else { return true };
                jira.ask = Some((Ask::DeleteAccount(account.id.clone()), String::new()));
            }
            _ if jira.active().is_none() => return false,
            (KeyCode::Char('/'), _) => {
                let current = if let Source::Jql(jql) = &jira.source { jql.clone() } else { String::new() };
                jira.ask = Some((Ask::Jql, current));
            }
            // On a board, mine are its cards of mine, in all its lanes, as the
            // app's own avatar; with no board, my open issues anywhere.
            (KeyCode::Char('i'), _) if matches!(jira.source, Source::Board(_)) => {
                if !jira.toggle_mine() {
                    self.status = t("Aún no sé quién eres en Jira; prueba en un momento").into();
                }
            }
            (KeyCode::Char('i'), _) => self.jira_new_source(Source::Mine),
            (KeyCode::Char('B'), _) => {
                jira.picker = Some(Picker { choices: Choices::Boards(None), filter: String::new(), selected: 0 });
                jira.fetch_boards("");
            }
            (KeyCode::Char('f'), _) => {
                let people = bento_jira::board::assignees(&jira.issues);
                jira.picker = Some(Picker { choices: Choices::People(people), filter: String::new(), selected: 0 });
            }
            (KeyCode::Char('r'), _) if jira.focus == Focus::Issue => {
                let related = jira.related();
                if related.is_empty() {
                    self.notice = t("Sin épica, subtareas ni enlaces").into();
                    return true;
                }
                jira.picker = Some(Picker { choices: Choices::Related(related), filter: String::new(), selected: 0 });
            }
            (KeyCode::Char('n'), _) => jira.pending = Some(JiraEdit::New),
            (KeyCode::Char('N'), _) => jira.pending = Some(JiraEdit::Bulk),
            (KeyCode::Char('m'), Some(issue)) => {
                if opened_moves.is_none() {
                    jira.fetch_moves(&issue);
                }
                jira.picker = Some(Picker { choices: Choices::Moves { key: issue.key, transitions: opened_moves }, filter: String::new(), selected: 0 });
            }
            (KeyCode::Char('c'), Some(issue)) => jira.pending = Some(JiraEdit::Comment(issue.key)),
            (KeyCode::Char('e'), Some(issue)) => jira.pending = Some(JiraEdit::Description(issue.key)),
            (KeyCode::Char('E'), Some(issue)) => jira.ask = Some((Ask::Estimate(issue.key), String::new())),
            (KeyCode::Char('o'), Some(issue)) => {
                let url = jira.active().map(|account| bento_jira::urls::browse_url(&account.site, &issue.key)).unwrap_or_default();
                if let Err(error) = bento_core::editor::open_url(&url) {
                    self.status = error;
                }
            }
            _ => return false,
        }
        true
    }

    /// A key while a question is asked. True when one is.
    pub(super) fn jira_ask_key(&mut self, code: KeyCode) -> bool {
        let Some(jira) = &mut self.jira else { return false };
        let Some((ask, typed)) = &mut jira.ask else { return false };
        if let Ask::DeleteAccount(id) = ask.clone() {
            match delete_task::answer(code) {
                Answer::Waiting => {}
                Answer::No => jira.ask = None,
                Answer::Yes => {
                    jira.ask = None;
                    self.jira_accounts_changed(bento_jira::account::delete(&id).map(|()| None));
                }
            }
            return true;
        }
        match code {
            KeyCode::Char(c) => typed.push(c),
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Esc => jira.ask = None,
            KeyCode::Enter => {
                let (ask, typed) = jira.ask.take().unwrap_or((Ask::Jql, String::new()));
                self.jira_answered(ask, typed.trim().to_string());
            }
            _ => {}
        }
        true
    }

    /// What a question's answer does.
    fn jira_answered(&mut self, ask: Ask, answer: String) {
        let Some(jira) = &mut self.jira else { return };
        match ask {
            Ask::Jql if answer.is_empty() => self.jira_new_source(Source::Mine),
            Ask::Jql => self.jira_new_source(Source::Jql(answer)),
            Ask::Estimate(key) if !answer.is_empty() => {
                jira.run(false, move |client| async move { client.set_estimate(&key, &answer).await.map(|()| t("✓ Estimación guardada").into()) });
            }
            Ask::Site if !answer.is_empty() => jira.ask = Some((Ask::Email { site: answer }, String::new())),
            Ask::Email { site } if !answer.is_empty() => jira.ask = Some((Ask::Token { site, email: answer }, String::new())),
            Ask::Token { site, email } if !answer.is_empty() => {
                let saved = bento_jira::account::set(&site, &email, &answer).map(|account| Some(account.id));
                self.jira_accounts_changed(saved);
            }
            _ => {}
        }
    }

    /// The accounts read again after one was picked, saved or deleted, on
    /// that one (or the first), with its last board.
    fn jira_accounts_changed(&mut self, changed: Result<Option<String>, String>) {
        let Some(jira) = &mut self.jira else { return };
        let picked = match changed {
            Ok(picked) => picked,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        jira.accounts = bento_jira::account::list().unwrap_or_default();
        jira.account = picked.and_then(|id| jira.accounts.iter().position(|a| a.id == id)).unwrap_or(0);
        jira.issues.clear();
        jira.columns.clear();
        jira.assignee.clear();
        jira.me = None;
        // Opening it keeps it as the account in use (`jira_new_source`).
        let source = jira.active().map(|account| source_of(&account.id));
        self.jira_rebuild();
        if let Some(source) = source {
            self.jira_new_source(source);
        }
    }

    /// A key while a picker is open. True when one is.
    pub(super) fn jira_picker_key(&mut self, code: KeyCode) -> bool {
        let Some(jira) = &mut self.jira else { return false };
        let Some(picker) = &mut jira.picker else { return false };
        let rows = picker.rows();
        let is_boards = matches!(picker.choices, Choices::Boards(_));
        match code {
            KeyCode::Esc => jira.picker = None,
            KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
            KeyCode::Down => picker.selected = (picker.selected + 1).min(rows.len().saturating_sub(1)),
            KeyCode::Char(c) => {
                picker.filter.push(c);
                picker.selected = 0;
                // Boards past the first page are found on the server, as the app does.
                if is_boards {
                    let filter = picker.filter.clone();
                    jira.fetch_boards(&filter);
                }
            }
            KeyCode::Backspace => {
                picker.filter.pop();
            }
            KeyCode::Enter => {
                let index = rows.get(picker.selected).map(|(index, _)| *index);
                let picker = jira.picker.take();
                if let (Some(picker), Some(index)) = (picker, index) {
                    self.jira_picked(picker.choices, index);
                }
            }
            _ => {}
        }
        true
    }

    /// What picking a row does.
    fn jira_picked(&mut self, choices: Choices, index: usize) {
        let Some(jira) = &mut self.jira else { return };
        match choices {
            Choices::Boards(boards) => {
                let Some(board) = boards.into_iter().flatten().nth(index) else { return };
                jira.assignee.clear();
                self.jira_new_source(Source::Board(board));
            }
            Choices::Moves { key, transitions } => {
                let Some(transition) = transitions.into_iter().flatten().nth(index) else { return };
                let word = format!("✓ {key} → {}", transition.to_name);
                jira.run(true, move |client| async move { client.apply_transition(&key, &transition.id).await.map(|()| word) });
            }
            Choices::Related(related) => {
                let Some((_, linked)) = related.into_iter().nth(index) else { return };
                let issue = bento_jira::issue::Issue {
                    key: linked.key,
                    summary: linked.summary,
                    status: linked.status,
                    status_category: linked.status_category,
                    kind: linked.kind,
                    ..Default::default()
                };
                jira.viewing = Some(issue.clone());
                self.jira_show(issue);
            }
            Choices::People(people) => {
                // The first row is everyone.
                jira.assignee = index.checked_sub(1).and_then(|i| people.get(i)).map(|p| p.id.clone()).unwrap_or_default();
                jira.keep_cursor();
            }
        }
    }

    /// The long text asked for, written in the editor and then sent to Jira.
    pub(in crate::tui) async fn run_jira_edit(&mut self, terminal: &mut ratatui::DefaultTerminal, events: &mut EventStream) -> std::io::Result<()> {
        let Some(jira) = &mut self.jira else { return Ok(()) };
        let Some(edit) = jira.pending.take() else { return Ok(()) };
        let before = match &edit {
            JiraEdit::Comment(_) => String::new(),
            JiraEdit::Description(key) => jira.opened.as_ref().filter(|(opened, _)| opened == key).and_then(|(_, o)| o.as_ref().as_ref().ok()).map(|o| o.detail.raw_description.clone()).unwrap_or_default(),
            JiraEdit::New => jira_form::new_issue_template(&jira.last_new),
            JiraEdit::Bulk => jira_form::bulk_template(&jira.last_new),
        };
        let file = editor::scratch_file("jira.txt");
        if let Err(error) = std::fs::write(&file, &before) {
            self.status = tf("No se pudo preparar el texto: {error}", &[("error", &error)]);
            return Ok(());
        }
        let ran = editor::run(terminal, events, &file).await?;
        let after = std::fs::read_to_string(&file).unwrap_or_else(|_| before.clone());
        let _ = std::fs::remove_file(&file);
        if let Err(message) = ran {
            self.status = message;
            return Ok(());
        }
        if after.trim() == before.trim() {
            return Ok(());
        }
        self.jira_send(edit, after);
        Ok(())
    }

    /// The edited text sent where it goes.
    fn jira_send(&mut self, edit: JiraEdit, text: String) {
        let Some(jira) = &mut self.jira else { return };
        match edit {
            JiraEdit::Comment(key) => jira.run(false, move |client| async move { client.add_comment(&key, &text).await.map(|()| t("✓ Comentario publicado").into()) }),
            JiraEdit::Description(key) => jira.run(false, move |client| async move { client.set_description(&key, text.trim()).await.map(|()| t("✓ Descripción guardada").into()) }),
            JiraEdit::New => match jira_form::read_new_issue(&text) {
                Ok(issue) => {
                    jira.last_new = issue.clone();
                    jira.run(true, move |client| async move { client.create(&issue).await.map(|key| tf("✓ Creada {key}", &[("key", &key)])) });
                }
                Err(error) => self.status = error,
            },
            JiraEdit::Bulk => match jira_form::read_bulk(&text) {
                Ok((fields, lines)) => {
                    jira.last_new = fields.clone();
                    jira.run(true, move |client| async move {
                        let report = client.create_bulk(&fields, &lines).await?;
                        let word = tf("✓ Creadas {created} de {total}", &[("created", &report.created.len()), ("total", &report.total)]);
                        if report.errors.is_empty() {
                            return Ok(word);
                        }
                        Err(format!("{word} · {}", report.errors.join(" · ")))
                    });
                }
                Err(error) => self.status = error,
            },
        }
    }
}
