//! The filter over a rail (Tasks, Notes): the line that shows it and the keys
//! that type it. What it matches is each tab's: for tasks,
//! `bento_review::task_badges`, shared with the app.

use crossterm::event::KeyCode;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use super::tasks::TasksState;
use crate::i18n::t;

/// The filter, as the line over the list: what is typed, or `placeholder`.
pub(super) fn line(filter: &str, typing: bool, placeholder: &'static str) -> Line<'static> {
    let dim = Style::new().fg(Color::DarkGray);
    match (typing, filter.is_empty()) {
        (true, _) => Line::from(vec![Span::styled("⌕ ", dim), Span::raw(filter.to_string()), Span::raw("▏")]),
        (false, true) => Line::from(Span::styled(placeholder, dim)),
        (false, false) => Line::from(vec![Span::styled("⌕ ", dim), Span::raw(filter.to_string())]),
    }
}

/// A key while the filter is being typed. Enter keeps it, Esc clears it.
pub(super) fn type_key(filter: &mut String, typing: &mut bool, code: KeyCode) {
    match code {
        KeyCode::Char(c) => filter.push(c),
        KeyCode::Backspace => { filter.pop(); }
        KeyCode::Enter => *typing = false,
        KeyCode::Esc => {
            filter.clear();
            *typing = false;
        }
        _ => {}
    }
}

impl TasksState {
    pub(super) fn header(&self) -> Vec<Line<'static>> {
        vec![line(&self.filter, self.typing, t("⌕ Filtrar tareas… (/)"))]
    }

    pub(super) fn filter_key(&mut self, code: KeyCode) {
        type_key(&mut self.filter, &mut self.typing, code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_builds_the_filter_enter_keeps_it_and_esc_clears_it() {
        let (mut filter, mut typing) = (String::new(), true);
        for code in [KeyCode::Char('i'), KeyCode::Char('a'), KeyCode::Char('x'), KeyCode::Backspace] {
            type_key(&mut filter, &mut typing, code);
        }
        assert_eq!((filter.as_str(), typing), ("ia", true));
        assert_eq!(line(&filter, typing, "⌕ Filtrar… (/)").to_string(), "⌕ ia▏");
        type_key(&mut filter, &mut typing, KeyCode::Enter);
        assert_eq!((filter.as_str(), typing), ("ia", false));
        type_key(&mut filter, &mut typing, KeyCode::Esc);
        assert_eq!(line(&filter, typing, "⌕ Filtrar… (/)").to_string(), "⌕ Filtrar… (/)");
    }
}
