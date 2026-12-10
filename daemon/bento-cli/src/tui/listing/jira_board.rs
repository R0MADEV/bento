//! A Jira board painted as the app paints it: its lanes side by side, each
//! with its count, and the issues as cards (key, summary, assignee). Which
//! lane an issue is in is `bento_jira::board`'s; this only lays the cards out
//! and says where each one landed, for clicks.

use std::ops::Range;

use bento_jira::board::BoardLane;
use bento_jira::issue::Issue;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::i18n::t;

const HEAD: Style = Style::new().fg(Color::Gray).add_modifier(Modifier::BOLD);
const COUNT: Style = Style::new().fg(Color::DarkGray);
const KEY: Style = Style::new().fg(Color::Indexed(4));
const PERSON: Style = Style::new().fg(Color::DarkGray);
/// The card picked, lifted off the board as the app's hover does.
const PICKED: Style = Style::new().bg(Color::Indexed(236));
/// Narrower than this a lane cannot hold a summary worth reading.
const MIN_LANE: u16 = 26;
/// A summary longer than this many lines is cut, as on the app's cards.
const SUMMARY_LINES: usize = 3;
/// The lane's heading and the blank line under it.
const HEAD_LINES: u16 = 2;

/// Where a card was drawn, counted from the board's top-left corner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::tui) struct CardSpot {
    pub(in crate::tui) lane: usize,
    pub(in crate::tui) card: usize,
    pub(in crate::tui) columns: Range<u16>,
    pub(in crate::tui) rows: Range<u16>,
}

pub(in crate::tui) struct Painted {
    pub(in crate::tui) lines: Vec<Line<'static>>,
    pub(in crate::tui) cards: Vec<CardSpot>,
}

/// `text` cut into lines of at most `width` columns, by words where it can.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let fits = line.is_empty() || line.width() + 1 + word.width() <= width;
        if !fits {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        // A word wider than the lane is cut where it overflows.
        while line.width() > width {
            let (head, rest) = split_at_width(&line, width);
            lines.push(head);
            line = rest;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn split_at_width(text: &str, width: usize) -> (String, String) {
    let mut used = 0;
    for (index, c) in text.char_indices() {
        used += c.width().unwrap_or(0);
        if used > width {
            return (text[..index].to_string(), text[index..].to_string());
        }
    }
    (text.to_string(), String::new())
}

/// The summary's lines, the last one ending in "…" when it had to be cut.
fn summary_lines(summary: &str, width: usize) -> Vec<String> {
    let mut lines = wrap(summary, width);
    if lines.len() > SUMMARY_LINES {
        lines.truncate(SUMMARY_LINES);
        let last = &mut lines[SUMMARY_LINES - 1];
        let (kept, _) = split_at_width(last, width.saturating_sub(1));
        *last = format!("{kept}…");
    }
    lines
}

/// A card's lines: key, summary, assignee, and a blank line after it.
fn card(issue: &Issue, width: usize, picked: bool) -> Vec<Vec<Span<'static>>> {
    let style = |base: Style| if picked { base.patch(PICKED) } else { base };
    let mut lines = vec![vec![Span::styled(issue.key.clone(), style(KEY))]];
    lines.extend(summary_lines(&issue.summary, width).into_iter().map(|line| vec![Span::styled(line, style(Style::new()))]));
    let person = if issue.assignee.is_empty() { t("sin asignar") } else { issue.assignee.as_str() };
    lines.push(vec![Span::styled(person.to_string(), style(PERSON))]);
    lines.push(Vec::new());
    lines
}

/// The lanes shown side by side, as many as fit, with the picked one in.
fn shown_lanes(count: usize, width: u16, picked_lane: usize) -> Range<usize> {
    let fit = usize::from((width / MIN_LANE).max(1)).min(count.max(1));
    let first = picked_lane.saturating_sub(fit - 1).min(count.saturating_sub(fit));
    first..(first + fit).min(count)
}

/// One lane's body: its cards' lines and where each card starts and ends.
fn lane_body(issues: &[Issue], width: usize, picked: Option<usize>) -> (Vec<Vec<Span<'static>>>, Vec<Range<usize>>) {
    let mut lines = Vec::new();
    let mut spans = Vec::new();
    for (index, issue) in issues.iter().enumerate() {
        let start = lines.len();
        lines.extend(card(issue, width, picked == Some(index)));
        // The blank line after the card is not the card.
        spans.push(start..lines.len() - 1);
    }
    (lines, spans)
}

/// How far a lane's body scrolls so the picked card is in its `height` rows.
fn offset_for(spans: &[Range<usize>], picked: Option<usize>, height: usize) -> usize {
    let Some(span) = picked.and_then(|index| spans.get(index)) else { return 0 };
    span.end.saturating_sub(height)
}

/// A run of spans padded with blanks to `width` columns.
fn padded(mut spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let used: usize = spans.iter().map(|span| span.content.width()).sum();
    let style = spans.last().map(|span| span.style).unwrap_or_default();
    spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), style));
    spans
}

/// The board in `width` by `height` cells: each lane titled with its count,
/// its cards under it, `picked` (lane, card) marked and kept in view.
pub(in crate::tui) fn board(lanes: &[BoardLane], titles: &[String], picked: (usize, usize), width: u16, height: u16) -> Painted {
    let shown = shown_lanes(lanes.len(), width, picked.0);
    let lane_width = width / (shown.len().max(1) as u16);
    // One blank column between lanes.
    let inner = usize::from(lane_width.saturating_sub(1));
    let body_height = usize::from(height.saturating_sub(HEAD_LINES));
    let mut columns: Vec<Vec<Vec<Span<'static>>>> = Vec::new();
    let mut cards = Vec::new();
    for (slot, lane_index) in shown.clone().enumerate() {
        let lane = &lanes[lane_index];
        let mine = (picked.0 == lane_index).then_some(picked.1);
        let title = titles.get(lane_index).map(String::as_str).unwrap_or(lane.name.as_str()).to_uppercase();
        let head = vec![Span::styled(title, HEAD), Span::styled(format!("  {}", lane.issues.len()), COUNT)];
        let (body, spans) = lane_body(&lane.issues, inner, mine);
        let offset = offset_for(&spans, mine, body_height);
        let x = slot as u16 * lane_width;
        for (card_index, span) in spans.iter().enumerate() {
            let visible = span.start.max(offset)..span.end.min(offset + body_height);
            if visible.is_empty() {
                continue;
            }
            let rows = (visible.start - offset) as u16 + HEAD_LINES..(visible.end - offset) as u16 + HEAD_LINES;
            cards.push(CardSpot { lane: lane_index, card: card_index, columns: x..x + inner as u16, rows });
        }
        let mut column = vec![head, Vec::new()];
        column.extend(body.into_iter().skip(offset).take(body_height));
        columns.push(column);
    }
    let mut lines = Vec::new();
    for row in 0..usize::from(height) {
        let mut spans = Vec::new();
        for column in &columns {
            spans.extend(padded(column.get(row).cloned().unwrap_or_default(), inner));
            spans.push(Span::raw(" "));
        }
        lines.push(Line::from(spans));
    }
    Painted { lines, cards }
}

/// The card under a click on the board, counted from its top-left corner.
pub(in crate::tui) fn card_at(cards: &[CardSpot], column: u16, row: u16) -> Option<(usize, usize)> {
    for spot in cards {
        let is_under_click = spot.columns.contains(&column) && spot.rows.contains(&row);
        if is_under_click {
            return Some((spot.lane, spot.card));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(key: &str, summary: &str) -> Issue {
        Issue { key: key.into(), summary: summary.into(), assignee: "Ana".into(), ..Issue::default() }
    }

    fn lane(name: &str, issues: Vec<Issue>) -> BoardLane {
        BoardLane { name: name.into(), category: None, issues }
    }

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn summaries_wrap_by_words_and_are_cut_after_three_lines() {
        assert_eq!(wrap("uno dos tres", 7), ["uno dos", "tres"]);
        assert_eq!(wrap("supercalifragilistico", 8), ["supercal", "ifragili", "stico"]);
        let long = summary_lines("a b c d e f g h i j k l", 3);
        assert_eq!(long.len(), 3);
        assert!(long[2].ends_with('…'));
    }

    #[test]
    fn lanes_sit_side_by_side_with_their_counts_and_cards() {
        let lanes = [lane("To Do", vec![issue("A-1", "First"), issue("A-2", "Second")]), lane("Done", vec![issue("A-3", "Third")])];
        let titles = ["Por hacer".to_string(), "Hecho".to_string()];
        let painted = board(&lanes, &titles, (0, 0), 60, 12);
        let head = text(&painted.lines[0]);
        assert!(head.starts_with("POR HACER  2"), "{head}");
        assert!(head.contains("HECHO  1"), "{head}");
        assert!(text(&painted.lines[2]).starts_with("A-1"));
        assert!(text(&painted.lines[2]).contains("A-3"), "the second lane beside the first");
        assert_eq!(painted.lines.len(), 12);
    }

    #[test]
    fn a_click_finds_its_card() {
        let lanes = [lane("To Do", vec![issue("A-1", "First"), issue("A-2", "Second")]), lane("Done", vec![issue("A-3", "Third")])];
        let painted = board(&lanes, &[], (0, 0), 60, 20);
        // Lane 0's first card: key, summary, assignee on rows 2..5.
        assert_eq!(card_at(&painted.cards, 3, 3), Some((0, 0)));
        assert_eq!(card_at(&painted.cards, 3, 6), Some((0, 1)), "after the blank line, the second card");
        assert_eq!(card_at(&painted.cards, 33, 2), Some((1, 0)), "the second lane");
        assert_eq!(card_at(&painted.cards, 3, 0), None, "the heading is no card");
    }

    #[test]
    fn the_picked_card_stays_in_view_and_its_lane_too() {
        let many: Vec<Issue> = (0..20).map(|n| issue(&format!("A-{n}"), "x")).collect();
        let painted = board(&[lane("To Do", many)], &[], (0, 19), 40, 12);
        let shown: Vec<String> = painted.lines.iter().map(text).collect();
        assert!(shown.iter().any(|line| line.starts_with("A-19")), "{shown:?}");
        assert_eq!(shown_lanes(8, 60, 7), 6..8, "two fit, the picked one is last");
        assert_eq!(shown_lanes(8, 60, 0), 0..2);
    }
}
