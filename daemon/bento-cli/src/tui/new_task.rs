//! "Nueva tarea…" at the foot of the Tasks rail, as in the app: a name typed
//! in, the repo it goes in when there are several, Enter creates it. The task
//! itself is made by the daemon (`tasks.new`) with the rule the app follows,
//! `bento_review::task_names`.

use crossterm::event::KeyCode;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use crate::i18n::t;

/// A task made, with its folder and what went wrong isolating its compose
/// (the task is there even so); or why it could not be made.
pub(super) type Created = Result<(String, Option<String>), String>;

/// Creates the task off the panel's loop, a worktree being slow to check out,
/// then isolates its compose as the app does after creating one.
pub(super) fn spawn_create(sender: tokio::sync::mpsc::UnboundedSender<Created>, repo: String, name: String) {
    tokio::spawn(async move {
        let _ = sender.send(create(&repo, &name).await);
    });
}

async fn create(repo: &str, name: &str) -> Created {
    let made = crate::request_data(serde_json::json!({ "id": "1", "cmd": "tasks.new", "cwd": repo, "data": name })).await;
    let made = made.map_err(|error| error.to_string())?;
    let path = made.get("path").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    // The daemon isolates its stack with it; no stack is not an error.
    let warning = made.get("isolateError").and_then(serde_json::Value::as_str).map(str::to_string);
    Ok((path, warning))
}

impl super::tasks::TasksState {
    /// Makes the task in the background; `background` brings it back.
    pub(super) fn create(&self, repo: String, name: String) {
        spawn_create(self.created.0.clone(), repo, name);
    }

    /// The task just made, once the list has it: the row to select.
    pub(super) fn take_wanted(&mut self) -> Option<String> {
        let wanted = self.wanted.as_ref()?;
        let is_listed = self.rows.iter().any(|row| &row.path == wanted);
        if !is_listed {
            return None;
        }
        self.wanted.take()
    }
}

/// The form while a name is being typed.
#[derive(Debug, PartialEq)]
pub(super) struct NewTask {
    pub(super) name: String,
    repos: Vec<String>,
    repo: usize,
}

/// What a key did to the form.
#[derive(Debug, PartialEq)]
pub(super) enum Typed {
    Typing,
    Cancel,
    Create { repo: String, name: String },
}

impl NewTask {
    /// Starts on `current`, the repo of the task selected, as the app starts
    /// on the project last picked.
    pub(super) fn new(repos: Vec<String>, current: Option<&str>) -> Self {
        let repo = repos.iter().position(|repo| Some(repo.as_str()) == current).unwrap_or(0);
        Self { name: String::new(), repos, repo }
    }

    /// Letters type the name, ↑↓ walk the repos, Enter creates, Esc gives up.
    pub(super) fn key(&mut self, code: KeyCode) -> Typed {
        let count = self.repos.len().max(1);
        match code {
            KeyCode::Char(letter) => self.name.push(letter),
            KeyCode::Backspace => {
                self.name.pop();
            }
            KeyCode::Down => self.repo = (self.repo + 1) % count,
            KeyCode::Up => self.repo = (self.repo + count - 1) % count,
            KeyCode::Esc => return Typed::Cancel,
            KeyCode::Enter => return self.created(),
            _ => {}
        }
        Typed::Typing
    }

    /// The task to create, once there is a name and somewhere to put it.
    fn created(&self) -> Typed {
        let name = self.name.trim();
        let Some(repo) = self.repos.get(self.repo).filter(|_| !name.is_empty()) else { return Typed::Typing };
        Typed::Create { repo: repo.clone(), name: name.to_string() }
    }
}

/// The form's lines under the bars: the hint while nobody types, or the name
/// being typed, over the repo it goes in when there is more than one.
pub(super) fn lines(form: Option<&NewTask>) -> Vec<Line<'static>> {
    let dim = Style::new().fg(Color::DarkGray);
    let mut lines = vec![Line::raw("")];
    let Some(form) = form else {
        lines.push(Line::from(Span::styled(t("+ Nueva tarea… (n)"), dim)));
        lines.push(Line::from(Span::styled(t("▸ Añadir proyecto… (a)"), dim)));
        return lines;
    };
    if let Some(repo) = form.repos.get(form.repo).filter(|_| form.repos.len() > 1) {
        let name = super::tasks::project_name(repo).to_string();
        lines.push(Line::from(vec![Span::raw(format!("▸ {name}")), Span::styled("  ↑↓", dim)]));
    }
    lines.push(Line::from(vec![Span::styled("+ ", dim), Span::raw(form.name.clone()), Span::raw("▏")]));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repos() -> Vec<String> {
        vec!["/x/deitu".into(), "/x/bento".into()]
    }

    fn typed(form: &mut NewTask, text: &str) {
        for letter in text.chars() {
            assert_eq!(form.key(KeyCode::Char(letter)), Typed::Typing);
        }
    }

    #[test]
    fn enter_creates_the_task_named_in_the_repo_shown() {
        let mut form = NewTask::new(repos(), Some("/x/bento"));
        typed(&mut form, "Login  ");
        form.key(KeyCode::Backspace);
        assert_eq!(form.key(KeyCode::Enter), Typed::Create { repo: "/x/bento".into(), name: "Login".into() });
    }

    #[test]
    fn a_blank_name_creates_nothing() {
        let mut form = NewTask::new(repos(), None);
        typed(&mut form, "  ");
        assert_eq!(form.key(KeyCode::Enter), Typed::Typing);
    }

    #[test]
    fn escape_lets_it_go() {
        let mut form = NewTask::new(repos(), None);
        typed(&mut form, "x");
        assert_eq!(form.key(KeyCode::Esc), Typed::Cancel);
    }

    #[test]
    fn up_and_down_pick_the_repo_and_wrap() {
        let mut form = NewTask::new(repos(), None);
        typed(&mut form, "a");
        form.key(KeyCode::Down);
        assert_eq!(form.key(KeyCode::Enter), Typed::Create { repo: "/x/bento".into(), name: "a".into() });
        form.key(KeyCode::Down);
        assert_eq!(form.key(KeyCode::Enter), Typed::Create { repo: "/x/deitu".into(), name: "a".into() });
        form.key(KeyCode::Up);
        assert_eq!(form.key(KeyCode::Enter), Typed::Create { repo: "/x/bento".into(), name: "a".into() });
    }

    #[test]
    fn with_no_repo_there_is_nowhere_to_create() {
        let mut form = NewTask::new(Vec::new(), None);
        typed(&mut form, "a");
        assert_eq!(form.key(KeyCode::Enter), Typed::Typing);
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn idle_it_says_how_to_start() {
        assert_eq!(text(&lines(None)), vec!["", "+ Nueva tarea… (n)", "▸ Añadir proyecto… (a)"]);
    }

    #[test]
    fn typing_it_shows_the_name_and_where_it_goes() {
        let mut form = NewTask::new(repos(), Some("/x/deitu"));
        typed(&mut form, "login");
        assert_eq!(text(&lines(Some(&form))), vec!["", "▸ deitu  ↑↓", "+ login▏"]);
        let single = NewTask::new(vec!["/x/deitu".into()], None);
        assert_eq!(text(&lines(Some(&single))), vec!["", "+ ▏"]);
    }
}
