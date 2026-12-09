//! "Eliminar tarea", as the app's task menu has it: asked first, with a
//! warning when there is uncommitted work, then done by the daemon
//! (`tasks.delete`: stack stopped, worktree and branch gone, its terminals
//! closed, agents' history dropped).

use crossterm::event::KeyCode;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use crate::i18n::{t, tf};

/// The task asked about.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Deleting {
    pub(super) repo: String,
    pub(super) path: String,
    pub(super) branch: Option<String>,
    /// Uncommitted changes, lost if it goes.
    pub(super) changes: u32,
}

/// The answer to "¿Eliminar?".
#[derive(Debug, PartialEq)]
pub(super) enum Answer {
    Waiting,
    No,
    Yes,
}

impl Deleting {
    pub(super) fn key(&self, code: KeyCode) -> Answer {
        answer(code)
    }
}

/// `s` (or `y`) deletes; `n`, Esc or `q` keep it. A task's or a note's.
pub(super) fn answer(code: KeyCode) -> Answer {
    match code {
        KeyCode::Char('s' | 'S' | 'y' | 'Y') => Answer::Yes,
        KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => Answer::No,
        _ => Answer::Waiting,
    }
}

/// "¿Eliminar …?" at the rail's foot, naming what goes, with `warnings`
/// over the way to answer.
pub(super) fn question(title: &'static str, subject: String, warnings: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let mut lines = vec![Line::raw(""), Line::from(Span::styled(title, Style::new().fg(Color::Red))), Line::raw(subject)];
    lines.extend(warnings);
    lines.push(Line::from(Span::styled("s sí · n no", Style::new().fg(Color::DarkGray))));
    lines
}

/// The question at the rail's foot.
pub(super) fn lines(deleting: &Deleting) -> Vec<Line<'static>> {
    let mut warnings = Vec::new();
    if deleting.changes > 0 {
        // Two lines: the rail is narrow.
        let warning = Style::new().fg(Color::Yellow);
        warnings.push(Line::from(Span::styled(tf("⚠ {count} cambios", &[("count", &deleting.changes)]), warning)));
        warnings.push(Line::from(Span::styled(t("sin commitear"), warning)));
    }
    question(t("¿Eliminar la tarea?"), deleting.branch.clone().unwrap_or_else(|| deleting.path.clone()), warnings)
}

/// The task gone, by its folder; or why it is still there.
pub(super) type Deleted = Result<String, String>;

/// Deletes it off the panel's loop (stopping a stack takes a while). The
/// daemon closes its terminals with it.
pub(super) fn spawn_delete(sender: tokio::sync::mpsc::UnboundedSender<Deleted>, deleting: Deleting) {
    tokio::spawn(async move {
        let _ = sender.send(delete(deleting).await);
    });
}

async fn delete(deleting: Deleting) -> Deleted {
    let request = serde_json::json!({
        "id": "1", "cmd": "tasks.delete", "cwd": deleting.repo, "path": deleting.path,
        "force": deleting.changes > 0, "data": deleting.branch,
    });
    crate::request_data(request).await.map_err(|error| error.to_string())?;
    Ok(deleting.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(changes: u32) -> Deleting {
        Deleting { repo: "/x/deitu".into(), path: "/x/deitu-login".into(), branch: Some("feat/login".into()), changes }
    }

    #[test]
    fn only_a_yes_deletes() {
        assert_eq!(task(0).key(KeyCode::Char('s')), Answer::Yes);
        assert_eq!(task(0).key(KeyCode::Char('y')), Answer::Yes);
        assert_eq!(task(0).key(KeyCode::Char('n')), Answer::No);
        assert_eq!(task(0).key(KeyCode::Esc), Answer::No);
        assert_eq!(task(0).key(KeyCode::Char('q')), Answer::No);
        assert_eq!(task(0).key(KeyCode::Enter), Answer::Waiting, "Enter is not a yes");
    }

    fn text(deleting: &Deleting) -> Vec<String> {
        lines(deleting).iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn it_asks_naming_the_branch() {
        assert_eq!(text(&task(0)), vec!["", "¿Eliminar la tarea?", "feat/login", "s sí · n no"]);
    }

    #[test]
    fn uncommitted_work_is_warned_about() {
        assert_eq!(text(&task(3)), vec!["", "¿Eliminar la tarea?", "feat/login", "⚠ 3 cambios", "sin commitear", "s sí · n no"]);
    }
}
