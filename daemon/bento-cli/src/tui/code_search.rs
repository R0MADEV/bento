//! Looking for a word across the task's files, in the changed files' own
//! pane: the box sits on the pane's top edge, the code stays in view with
//! every match marked as you type, and ↵/↓ and ↑ walk the results across the
//! whole task, changed or not. The search itself is the daemon's `tasks.grep`
//! (`bento_review::grep`), asked again a moment after the typing stops.

use std::time::{Duration, Instant};

use bento_review::grep::Found;
use crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use crate::i18n::{t, tf};

/// What a key asked for.
#[derive(Debug, PartialEq)]
pub(super) enum Did {
    Nothing,
    Close,
    /// To a result: into the diff when it shows it, else a look at the file.
    Go(Found),
}

/// A file around a result the diff does not show.
#[derive(Debug, PartialEq)]
pub(super) struct Look {
    pub(super) found: Found,
    /// The file's lines, the first of them being line `first`.
    pub(super) lines: Vec<String>,
    pub(super) first: u32,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct CodeSearch {
    pub(super) query: String,
    /// What the last search found, kept on screen until the next one lands.
    pub(super) results: Option<Result<Vec<Found>, String>>,
    /// When to search, once the typing has paused.
    pub(super) due: Option<Instant>,
    searching: bool,
    /// The result gone to last.
    chosen: Option<usize>,
    pub(super) look: Option<Look>,
}

/// How long the typing pauses before the files are searched: one search per
/// word rather than per letter.
const PAUSE: Duration = Duration::from_millis(150);
/// Lines of a file shown on either side of the one found.
const AROUND: u32 = 12;

/// The words looked for and what came back.
pub(super) type Searched = (String, Result<Vec<Found>, String>);

/// Searches the task at `cwd` off the panel's loop: a big tree takes a while.
pub(super) fn spawn_search(sender: tokio::sync::mpsc::UnboundedSender<Searched>, cwd: String, query: String) {
    tokio::spawn(async move {
        let request = serde_json::json!({ "id": "1", "cmd": "tasks.grep", "cwd": cwd, "data": query });
        let answer = crate::request_data(request).await.map_err(|error| error.to_string());
        let found = answer.and_then(|data| serde_json::from_value::<Vec<Found>>(data).map_err(|error| error.to_string()));
        let _ = sender.send((query, found));
    });
}

impl CodeSearch {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Letters type and search as they go; ↵ or ↓ to the next result, ↑ to
    /// the one before; Esc closes (a look at a file first).
    pub(super) fn key(&mut self, code: KeyCode, now: Instant) -> Did {
        if self.look.is_some() {
            match code {
                KeyCode::Esc | KeyCode::Left => {
                    self.look = None;
                    return Did::Nothing;
                }
                // Walking on leaves the look for the next result.
                KeyCode::Enter | KeyCode::Down | KeyCode::Up => self.look = None,
                _ => return Did::Nothing,
            }
        }
        match code {
            KeyCode::Char(letter) => self.edit(now, |query| query.push(letter)),
            KeyCode::Backspace => self.edit(now, |query| {
                query.pop();
            }),
            KeyCode::Enter | KeyCode::Down => return self.step(1),
            KeyCode::Up => return self.step(-1),
            KeyCode::Esc => return Did::Close,
            _ => {}
        }
        Did::Nothing
    }

    /// The words changed: searched again once the typing pauses.
    fn edit(&mut self, now: Instant, change: impl FnOnce(&mut String)) {
        change(&mut self.query);
        self.chosen = None;
        let is_blank = self.query.trim().is_empty();
        if is_blank {
            self.results = None;
        }
        self.due = (!is_blank).then_some(now + PAUSE);
    }

    /// To the result `by` places on, wrapping at either end; from none, ↓
    /// starts at the first and ↑ at the last.
    fn step(&mut self, by: isize) -> Did {
        let count = self.found().len();
        if count == 0 {
            return Did::Nothing;
        }
        let next = match self.chosen {
            None if by > 0 => 0,
            None => count - 1,
            Some(index) => (index as isize + by).rem_euclid(count as isize) as usize,
        };
        self.chosen = Some(next);
        Did::Go(self.found()[next].clone())
    }

    fn found(&self) -> &[Found] {
        match &self.results {
            Some(Ok(found)) => found,
            _ => &[],
        }
    }

    /// The words to search now, if the typing paused long enough.
    pub(super) fn take_due(&mut self, now: Instant) -> Option<String> {
        let is_due = self.due.is_some_and(|due| now >= due);
        if !is_due {
            return None;
        }
        self.due = None;
        self.searching = true;
        Some(self.query.trim().to_string())
    }

    /// The search for `query` came back; an answer to older words is dropped.
    pub(super) fn arrived(&mut self, query: &str, results: Result<Vec<Found>, String>) {
        if query != self.query.trim() {
            return;
        }
        self.searching = false;
        self.results = Some(results);
        self.chosen = None;
    }

    /// The box and where the search is, for the pane's top edge.
    pub(super) fn bar(&self) -> String {
        let keys = t("↵↓ siguiente · ↑ anterior · Esc cerrar");
        let state = match &self.results {
            _ if self.query.trim().is_empty() => t("escribe para buscar en toda la tarea · Esc cerrar").to_string(),
            _ if self.searching || self.due.is_some() => t("buscando…").to_string(),
            None => t("buscando…").to_string(),
            Some(Err(error)) => error.clone(),
            Some(Ok(found)) if found.is_empty() => t("sin resultados · Esc cerrar").to_string(),
            Some(Ok(found)) => {
                let cut = if found.len() >= bento_review::grep::MOST { t(" (los primeros)") } else { "" };
                match self.chosen {
                    Some(index) => format!("{}/{}{cut} · {keys}", index + 1, found.len()),
                    None => format!("{}{cut} · {keys}", tf("{count} resultados", &[("count", &found.len())])),
                }
            }
        };
        format!("⌕ {}▏ · {state}", self.query)
    }
}

/// Waits until `due`, or for ever when nothing is due.
pub(super) async fn pause_over(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due.into()).await,
        None => std::future::pending().await,
    }
}

/// A look at `found` in the file `text`, around its line.
pub(super) fn look(found: Found, text: &str) -> Look {
    let first = found.line.saturating_sub(AROUND).max(1);
    let count = (found.line + AROUND + 1 - first) as usize;
    let lines = text.lines().skip(first as usize - 1).take(count).map(str::to_string).collect();
    Look { found, lines, first }
}

const DIM: Style = Style::new().fg(Color::DarkGray);
const MATCH: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
/// Where a result was gone to: tinted, an arrow in front.
const SPOT: Style = Style::new().bg(Color::Indexed(58));

/// Marks view line `spot` among `lines`, the first of which is line `first`:
/// the result just gone to, so the eye finds it.
pub(super) fn mark_spot(lines: &mut [Line<'static>], first: usize, spot: usize) {
    let Some(line) = spot.checked_sub(first).and_then(|offset| lines.get_mut(offset)) else { return };
    // The arrow takes the first blank of the line's indent, so nothing moves.
    if let Some(lead) = line.spans.first_mut().filter(|span| span.content.starts_with(' ')) {
        lead.content = format!("▶{}", &lead.content[1..]).into();
    }
    for span in &mut line.spans {
        span.style = span.style.patch(SPOT);
    }
}

/// Marks every `query` in the code of `lines` (not their numbers or signs),
/// in any case when it is lowercase, as the search goes.
pub(super) fn mark_matches(lines: &mut [Line<'static>], query: &str) {
    if query.is_empty() {
        return;
    }
    let is_any_case = !query.chars().any(char::is_uppercase);
    let fold = |letter: char| if is_any_case { letter.to_ascii_lowercase() } else { letter };
    let needle: Vec<char> = query.chars().map(fold).collect();
    for line in lines {
        // Last first, so marking one side does not move the other.
        for code in super::code_selection::code_ranges(line).into_iter().rev() {
            let mut text: Vec<char> = Vec::new();
            for span in &line.spans[code.clone()] {
                for letter in span.content.chars() {
                    text.push(fold(letter));
                }
            }
            let hits = matched(&text, &needle);
            if hits.iter().any(|hit| *hit) {
                let pieces = cut_at_hits(&line.spans[code.clone()], &hits);
                line.spans.splice(code, pieces);
            }
        }
    }
}

/// Which characters of `text` fall in a match of `needle`, left to right
/// and without overlaps.
fn matched(text: &[char], needle: &[char]) -> Vec<bool> {
    let mut hits = vec![false; text.len()];
    let mut at = 0;
    while at + needle.len() <= text.len() {
        if text[at..at + needle.len()] == *needle {
            hits[at..at + needle.len()].fill(true);
            at += needle.len();
        } else {
            at += 1;
        }
    }
    hits
}

/// `spans` cut where a match starts or ends, the matched pieces marked.
fn cut_at_hits(spans: &[Span<'static>], hits: &[bool]) -> Vec<Span<'static>> {
    let mut pieces = Vec::new();
    let mut at = 0;
    for span in spans {
        let mut piece = String::new();
        let mut in_hit = None;
        for letter in span.content.chars() {
            let hit = hits[at];
            if in_hit.is_some_and(|was| was != hit) {
                pieces.push(styled(std::mem::take(&mut piece), span.style, in_hit == Some(true)));
            }
            in_hit = Some(hit);
            piece.push(letter);
            at += 1;
        }
        if !piece.is_empty() {
            pieces.push(styled(piece, span.style, in_hit == Some(true)));
        }
    }
    pieces
}

fn styled(text: String, style: Style, is_hit: bool) -> Span<'static> {
    Span::styled(text, if is_hit { style.patch(MATCH) } else { style })
}

/// The look at a file filling the pane: where it is, then its lines, the one
/// found marked in the middle.
pub(super) fn look_lines(look: &Look, height: usize) -> Vec<Line<'static>> {
    let title = format!("{}:{} · {}", look.found.path, look.found.line, t("fuera de los cambios de esta tarea · Esc volver"));
    let mut lines = vec![Line::from(Span::styled(title, Style::new().add_modifier(Modifier::BOLD))), Line::raw("")];
    let at = (look.found.line - look.first) as usize;
    // The line found in the middle, what leads to it above.
    let skip = at.saturating_sub(height.saturating_sub(2) / 2);
    for (offset, text) in look.lines.iter().enumerate().skip(skip) {
        let number = look.first + offset as u32;
        let mut line = [Line::from(vec![Span::styled(format!("{number:>4}  "), DIM), Span::raw(text.clone())])];
        if number == look.found.line {
            mark_spot(&mut line, 0, 0);
        }
        lines.extend(line);
    }
    lines.truncate(height);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, line: u32, text: &str) -> Found {
        Found { path: path.into(), line, text: text.into() }
    }

    fn results() -> Vec<Found> {
        vec![found("src/a.ts", 3, "const timelineRef = 1;"), found("src/a.ts", 9, "timelineRef.x"), found("src/b.ts", 1, "import { timelineRef }")]
    }

    fn typed(search: &mut CodeSearch, text: &str, now: Instant) {
        for letter in text.chars() {
            assert_eq!(search.key(KeyCode::Char(letter), now), Did::Nothing);
        }
    }

    /// Typed and searched, the results in.
    fn searched() -> CodeSearch {
        let now = Instant::now();
        let mut search = CodeSearch::new();
        typed(&mut search, "timelineRef", now);
        let query = search.take_due(now + PAUSE).unwrap();
        search.arrived(&query, Ok(results()));
        search
    }

    #[test]
    fn it_searches_once_the_typing_pauses() {
        let now = Instant::now();
        let mut search = CodeSearch::new();
        typed(&mut search, "time", now);
        assert_eq!(search.take_due(now), None, "still typing");
        typed(&mut search, "line ", now + PAUSE / 2);
        search.key(KeyCode::Backspace, now + PAUSE / 2);
        assert_eq!(search.take_due(now + PAUSE), None, "the pause starts again with each key");
        assert_eq!(search.take_due(now + PAUSE / 2 + PAUSE), Some("timeline".into()));
        assert_eq!(search.take_due(now + PAUSE * 9), None, "once");
    }

    #[test]
    fn nothing_typed_searches_nothing() {
        let now = Instant::now();
        let mut search = CodeSearch::new();
        typed(&mut search, " ", now);
        assert_eq!(search.take_due(now + PAUSE), None);
    }

    #[test]
    fn an_old_answer_is_dropped() {
        let now = Instant::now();
        let mut search = CodeSearch::new();
        typed(&mut search, "new", now);
        search.arrived("old", Ok(results()));
        assert_eq!(search.results, None);
    }

    #[test]
    fn enter_and_down_walk_forward_up_back_and_both_wrap() {
        let now = Instant::now();
        let mut search = searched();
        assert_eq!(search.key(KeyCode::Enter, now), Did::Go(results()[0].clone()));
        assert_eq!(search.key(KeyCode::Down, now), Did::Go(results()[1].clone()));
        assert_eq!(search.key(KeyCode::Enter, now), Did::Go(results()[2].clone()));
        assert_eq!(search.key(KeyCode::Enter, now), Did::Go(results()[0].clone()), "wraps to the first");
        assert_eq!(search.key(KeyCode::Up, now), Did::Go(results()[2].clone()), "and back to the last");
    }

    #[test]
    fn up_first_goes_to_the_last() {
        let mut search = searched();
        assert_eq!(search.key(KeyCode::Up, Instant::now()), Did::Go(results()[2].clone()));
    }

    #[test]
    fn esc_leaves_a_look_first_then_closes() {
        let now = Instant::now();
        let mut search = searched();
        search.look = Some(look(results()[2].clone(), "import { timelineRef }\n"));
        assert_eq!(search.key(KeyCode::Esc, now), Did::Nothing);
        assert_eq!(search.look, None);
        assert_eq!(search.key(KeyCode::Esc, now), Did::Close);
    }

    #[test]
    fn walking_on_from_a_look_leaves_it() {
        let now = Instant::now();
        let mut search = searched();
        search.key(KeyCode::Enter, now);
        search.look = Some(look(results()[0].clone(), "const timelineRef = 1;\n"));
        assert_eq!(search.key(KeyCode::Enter, now), Did::Go(results()[1].clone()));
        assert_eq!(search.look, None);
    }

    #[test]
    fn the_bar_says_where_the_search_is() {
        let now = Instant::now();
        let mut search = CodeSearch::new();
        assert!(search.bar().starts_with("⌕ ▏ · escribe para buscar en toda la tarea"), "{}", search.bar());
        typed(&mut search, "zz", now);
        search.take_due(now + PAUSE);
        assert!(search.bar().starts_with("⌕ zz▏ · buscando…"), "{}", search.bar());
        search.arrived("zz", Ok(vec![]));
        assert!(search.bar().starts_with("⌕ zz▏ · sin resultados"), "{}", search.bar());
        let mut found = searched();
        assert!(found.bar().starts_with("⌕ timelineRef▏ · 3 resultados · ↵↓ siguiente · ↑ anterior · Esc cerrar"), "{}", found.bar());
        found.key(KeyCode::Down, now);
        assert!(found.bar().starts_with("⌕ timelineRef▏ · 1/3"), "{}", found.bar());
    }

    fn marked(line: &Line) -> String {
        let mut pieces: Vec<&str> = Vec::new();
        for span in &line.spans {
            if span.style.bg != MATCH.bg {
                continue;
            }
            pieces.push(span.content.as_ref());
        }
        pieces.join("|")
    }

    #[test]
    fn matches_are_marked_in_the_code_across_its_colours() {
        // As `diff_view::unified_line`: the number, the sign, then the code
        // in highlighted pieces.
        let mut lines = vec![Line::from(vec![Span::raw("     12 "), Span::raw("+"), Span::raw("con"), Span::raw("st x = CONST12;")])];
        mark_matches(&mut lines, "const");
        assert_eq!(marked(&lines[0]), "con|st|CONST", "any case, across two pieces");
        assert_eq!(lines[0].to_string(), "     12 +const x = CONST12;", "nothing moved");
        let mut exact = vec![Line::from(vec![Span::raw("     12 "), Span::raw("+"), Span::raw("const x = CONST;")])];
        mark_matches(&mut exact, "CONST");
        assert_eq!(marked(&exact[0]), "CONST", "an uppercase letter: as typed");
    }

    #[test]
    fn numbers_and_both_columns_are_handled() {
        let side = |code: &'static str| vec![Span::raw("   12 "), Span::raw("+"), Span::raw(code), Span::raw("  ")];
        let mut spans = vec![Span::raw("    ")];
        spans.extend(side("a12"));
        spans.push(Span::raw("│"));
        spans.extend(side("b12"));
        let mut lines = vec![Line::from(spans)];
        mark_matches(&mut lines, "12");
        assert_eq!(marked(&lines[0]), "12|12", "in the code of each side, not in its number");
    }

    #[test]
    fn a_look_shows_the_file_around_the_line() {
        let file: String = (1..=40).map(|number| format!("line {number}\n")).collect();
        let look = look(found("src/c.ts", 20, "line 20"), &file);
        assert_eq!(look.first, 8);
        assert_eq!(look.lines.last().map(String::as_str), Some("line 32"));
        let shown: Vec<String> = look_lines(&look, 10).iter().map(|line| line.to_string()).collect();
        assert!(shown[0].starts_with("src/c.ts:20"), "{shown:?}");
        assert_eq!(shown.iter().position(|line| line.contains("▶ 20  line 20")), Some(6), "in the middle: {shown:?}");
    }

    #[test]
    fn the_spot_gone_to_is_tinted_with_an_arrow() {
        let row = || Line::from(vec![Span::raw("    "), Span::raw("   25 "), Span::raw("+const mine")]);
        let mut lines = vec![row(), row(), row()];
        mark_spot(&mut lines, 10, 11);
        assert_eq!(lines[1].to_string(), "▶      25 +const mine", "the arrow takes the blank in front");
        assert!(lines[1].spans.iter().all(|span| span.style.bg == SPOT.bg));
        assert!(lines[0].spans.iter().all(|span| span.style.bg.is_none()));
        mark_spot(&mut lines, 10, 40);
        assert_eq!(lines[2].to_string(), "       25 +const mine", "off screen, nothing");
    }
}
