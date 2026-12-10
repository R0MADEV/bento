//! How each row of the files panel is drawn: the file's, and the ones of

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::ListItem;
use serde_json::Value;

use super::format::{split_rows, DiffRow, FileFilter};
use crate::tui::diff_view::{fit, split_line, unified_line};
use super::visible::PaneRow;
use super::{InputPurpose, ReviewState};
use crate::i18n::{t, tf};

const DIM: Style = Style::new().fg(Color::Indexed(8));

/// Draws a row: a file, or a line of the diff of the one it has open.
pub(super) fn pane_row_item<'a>(
    review: &ReviewState,
    row: &'a PaneRow<'a>,
    width: u16,
    index: usize,
    marks: Marks,
) -> ListItem<'a> {
    let marker = comment_marker(marks, super::visible::row_line(row), marks.selected == index);
    match row {
        PaneRow::File(file) => file_item(review, file),
        PaneRow::Diff { row, path } => ListItem::new(prefixed(marker, unified_line(row, path, 0))),
        PaneRow::Split { row, path } => ListItem::new(prefixed(marker, split_line(row, width, path, 0))),
        PaneRow::Comment(comment) => ListItem::new(comment_line(review, comment)),
        // The folder, dim and with its slash: it's a label, not something you open.
        PaneRow::Dir(dir) => ListItem::new(Line::from(Span::styled(format!("{dir}/"), DIM))),
    }
}

/// A comment already posted: who and what, under its line. The body goes on a
/// single line —line breaks swallow the list— and clipped, since a long
/// comment would cover the diff it explains.
fn comment_line(review: &ReviewState, comment: &Value) -> Line<'static> {
    // Resolved: the usual mark and everything grey, like an already reviewed
    // file. It stays, since a closed thread gets reread too.
    let settled = comment
        .get("id")
        .and_then(Value::as_u64)
        .is_some_and(|id| review.is_resolved(id));
    let who = comment
        .get("user")
        .and_then(|u| u.get("login"))
        .and_then(Value::as_str)
        .unwrap_or("?");
    let body: String = comment.get("body").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let (mark, name_style) = match settled {
        true => ("    ✓ ", DIM),
        false => ("    💬 ", Style::new().fg(Color::Indexed(4))),
    };
    // When it was said: one from a month ago doesn't weigh the same as this
    // morning's. Same short format as the review history.
    let when = comment
        .get("created_at")
        .and_then(Value::as_str)
        .map(super::format::short_timestamp)
        .unwrap_or_default();
    Line::from(vec![
        Span::styled(mark, DIM),
        Span::styled(format!("{who} "), name_style),
        Span::styled(format!("{when}  "), DIM),
        Span::styled(fit(&body, 80), DIM),
    ])
}

/// The row with its comment marker in front, without shifting the rest: the
/// gap is always there, with or without the sign.
fn prefixed(marker: &'static str, line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::styled(marker, Style::new().fg(Color::Indexed(4)))];
    spans.extend(line.spans);
    Line::from(spans)
}

fn file_item<'a>(review: &ReviewState, file: &'a Value) -> ListItem<'a> {
    let status = file.get("status").and_then(Value::as_str).unwrap_or("?");
    let full = file.get("path").and_then(Value::as_str).unwrap_or("");
    // With the tree on, without repeating the folder already in its header.
    let path = match review.tree {
        true => leaf(full),
        false => full,
    };
    let added = file.get("added").and_then(Value::as_i64).unwrap_or(0);
    let deleted = file.get("deleted").and_then(Value::as_i64).unwrap_or(0);
    let checkbox = if review.reviewed.contains(full) { "[x]" } else { "[ ]" };
    // The triangle says whether the diff is expanded, which is the only thing
    // that tells an open row from a closed one when the diff is off
    // screen.
    let caret = if review.is_expanded(full) { "▾" } else { "▸" };
    let indent = if review.tree { "  " } else { "" };
    ListItem::new(format!("{indent}{caret} {checkbox} {status}  {path}  +{added}/-{deleted}"))
}

/// The diff rows of an already split file, in whatever mode is set.
pub(super) fn pane_rows_of(state: &ReviewState, path: &str, rows: &[DiffRow]) -> Vec<PaneRow<'static>> {
    let rows = rows.to_vec();
    match state.split {
        true => split_rows(rows)
            .into_iter()
            .map(|row| PaneRow::Split { path: path.to_string(), row })
            .collect(),
        false => rows
            .into_iter()
            .map(|row| PaneRow::Diff { path: path.to_string(), row })
            .collect(),
    }
}

/// The bar above the list: the search and the four filters with their
/// counts, like the desktop. `f` used to switch filters without saying how many
/// files there were of each kind or whether a search was still set.
pub(super) fn filter_bar(review: &ReviewState) -> Line<'static> {
    let mut spans = vec![Span::styled(t("Buscar (F3): "), DIM)];
    match review.file_search.is_empty() {
        true => spans.push(Span::styled("todos", DIM)),
        false => spans.push(Span::styled(review.file_search.clone(), Style::new().fg(Color::Yellow))),
    }
    spans.push(Span::styled("  ·  ", DIM));
    for (filter, count) in review.filter_counts() {
        spans.push(chip(filter, count, filter == review.file_filter));
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled("(f)", DIM));
    Line::from(spans)
}

/// Where each chip starts and ends in the bar, measuring the same thing that is
/// drawn: they carry the count inside, so their width changes and a table of
/// fixed positions would point at the neighbouring one.
pub(super) fn chip_ranges(review: &ReviewState) -> Vec<(u16, u16)> {
    let search = match review.file_search.is_empty() {
        true => "todos".to_string(),
        false => review.file_search.clone(),
    };
    // In characters, not bytes: the bar's `·` takes two, and counting it
    // as two columns pointed at the next chip.
    let prefix = t("Buscar (F3): ").chars().count() + "  ·  ".chars().count();
    let mut left = (prefix + search.chars().count()) as u16;
    let mut ranges = Vec::new();
    for (filter, count) in review.filter_counts() {
        let width = chip_text(filter, count).chars().count() as u16;
        ranges.push((left, left + width));
        left += width + 1;
    }
    ranges
}

fn chip_text(filter: FileFilter, count: usize) -> String {
    match filter {
        FileFilter::All => tf(" Todos {count} ", &[("count", &count)]),
        FileFilter::Added => tf(" +{count} nuevos ", &[("count", &count)]),
        FileFilter::Modified => tf(" ~{count} modificados ", &[("count", &count)]),
        FileFilter::Deleted => tf(" -{count} borrados ", &[("count", &count)]),
        FileFilter::Commented => tf(" {count} comentados ", &[("count", &count)]),
    }
}

/// A filter with its count. The active one goes in reverse video: in a terminal
/// without a mouse it's the only thing that says which of the four is acting.
fn chip(filter: FileFilter, count: usize, active: bool) -> Span<'static> {
    let text = chip_text(filter, count);
    let style = match active {
        true => Style::new().add_modifier(ratatui::style::Modifier::REVERSED),
        false => DIM,
    };
    Span::styled(text, style)
}

/// The three PR buttons, with their key and color: the same ones the
/// desktop puts under the comment box.
pub(super) fn pr_buttons() -> Vec<(&'static str, char, Color)> {
    vec![
        (t("Enviar comentario"), 'a', Color::Indexed(4)),
        (t("Aprobar"), 'y', Color::Green),
        (t("Pedir cambios"), 'n', Color::Red),
    ]
}

/// Where each one starts and ends, and which key it asks for.
pub(super) fn button_ranges() -> Vec<(u16, u16, char)> {
    let mut left = 0u16;
    let mut ranges = Vec::new();
    for (label, key, _) in pr_buttons() {
        let width = label.chars().count() as u16 + 6;
        ranges.push((left, left + width, key));
        left += width + 1;
    }
    ranges
}

pub(super) fn buttons_line() -> Line<'static> {
    let mut spans = Vec::new();
    for (label, key, color) in pr_buttons() {
        spans.push(Span::styled(format!(" {label} ({key}) "), Style::new().fg(color).bg(Color::Indexed(236))));
        spans.push(Span::raw(" "));
    }
    Line::from(spans)
}

/// The rows an in-progress comment opens, under the line it comments on. On
/// the desktop the box appears right there: at the very bottom you can't see
/// which line you're writing about, which is what you need in front of you.
pub(super) fn comment_box(review: &ReviewState) -> Vec<ListItem<'static>> {
    let Some(InputPurpose::InlineComment(line)) = review.input_purpose else {
        return Vec::new();
    };
    let what = match review.comment_range() {
        Some((first, last)) => tf("líneas {first}-{last}", &[("first", &first), ("last", &last)]),
        None => tf("línea {line}", &[("line", &line)]),
    };
    let title = tf("    ╭ comentario en {what} · Enter enviar · Esc cancelar", &[("what", &what)]);
    vec![
        ListItem::new(Line::from(Span::styled(title, Style::new().fg(Color::Indexed(4))))),
        ListItem::new(Line::from(vec![
            Span::styled("    │ ", Style::new().fg(Color::Indexed(4))),
            Span::raw(format!("{}▏", review.input)),
        ])),
    ]
}

/// The desktop's `+`: says that line accepts a comment. Only with a PR
/// open, which is when there's somewhere to send it.
/// Computed from what the drawing already has at hand —this row's line and
/// the frame's range— rather than asking the panel again: each question
/// rebuilds the rows, and that means reparsing every open diff for each
/// line drawn.
pub(super) fn comment_marker(marks: Marks, line: Option<u64>, selected: bool) -> &'static str {
    if !marks.has_pr {
        return "  ";
    }
    // A band for the dragged block, like GitHub's highlight: without it
    // you can't see how far what you're about to comment on reaches.
    if let (Some((first, last)), Some(line)) = (marks.range, line) {
        if line >= first && line <= last {
            return "┃ ";
        }
    }
    match selected && line.is_some() {
        true => "+ ",
        false => "  ",
    }
}

/// What's needed to mark the rows, computed once per frame.
#[derive(Clone, Copy)]
pub(super) struct Marks {
    pub(super) has_pr: bool,
    pub(super) range: Option<(u64, u64)>,
    pub(super) selected: usize,
}

impl Marks {
    pub(super) fn of(review: &ReviewState) -> Self {
        Self {
            has_pr: review.current_pr.is_some(),
            range: review.comment_range(),
            selected: review.files_selected,
        }
    }
}

/// A row of the grouped list: the folder, or one of its files. With sixty
/// files, a flat list of long paths doesn't say which part of the project
/// each change belongs to.
pub(super) enum TreeRow<'a> {
    Dir(String),
    File(&'a Value),
}

/// The files grouped by folder, by the core's rule (`bento_review::file_tree`)
/// that the desktop and the phone group with too.
pub(super) fn grouped<'a>(files: &[&'a Value]) -> Vec<TreeRow<'a>> {
    let paths: Vec<&str> = files.iter().map(|f| f.get("path").and_then(Value::as_str).unwrap_or("")).collect();
    let mut rows = Vec::new();
    for entry in bento_review::file_tree::tree(&paths) {
        match entry {
            bento_review::file_tree::TreeEntry::Dir { name } => rows.push(TreeRow::Dir(name)),
            bento_review::file_tree::TreeEntry::File { index } => {
                let Some(file) = files.get(index as usize) else { continue };
                rows.push(TreeRow::File(file));
            }
        }
    }
    rows
}

/// A file's name without the folder, which is already in its header.
pub(super) fn leaf(path: &str) -> &str {
    path.rsplit_once('/').map(|(_, name)| name).unwrap_or(path)
}
