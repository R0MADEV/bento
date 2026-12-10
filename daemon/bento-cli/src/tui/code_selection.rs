//! Lines of code picked with the mouse in the Tasks diff, to copy. The
//! terminal's own selection runs across the whole screen, rail and dock
//! included; this one stays inside the pane and, in two columns, on one side.

use std::ops::RangeInclusive;

use ratatui::style::{Color, Style};
use ratatui::text::Line;

/// The tint of picked code, the same blue the terminal selects with.
pub(super) const SELECTED: Color = Color::Indexed(60);

/// Which code a selection takes: one column of two, or the only one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Old,
    New,
    Whole,
}

/// The lines between where the drag began and where it is now (lines of the
/// whole view, scroll included), on one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) anchor: usize,
    pub(super) head: usize,
    pub(super) side: Side,
}

impl Selection {
    pub(super) fn lines(&self) -> RangeInclusive<usize> {
        self.anchor.min(self.head)..=self.anchor.max(self.head)
    }
}

/// The side a press `column` cells into a pane `width` wide fell on. Two
/// columns split as `diff_view::split_line` lays them: an indent of four,
/// then the old half, the divider and the new half.
pub(super) fn side_at(split: bool, width: u16, column: u16) -> Side {
    if !split {
        return Side::Whole;
    }
    let divider = 4 + width.saturating_sub(5) / 2;
    if column < divider { Side::Old } else { Side::New }
}

/// The spans of `line` holding `side`'s code: past the number and the sign,
/// short of the padding a column of two is filled out with. None when the
/// line has no such side or nothing there.
pub(super) fn code_range(line: &Line, side: Side) -> Option<std::ops::Range<usize>> {
    let divider = line.spans.iter().position(|span| span.content == "│");
    // Where the side's number starts, where it ends, and whether it ends in
    // padding.
    let (start, end, padded) = match (side, divider) {
        (Side::Whole, _) => (0, line.spans.len(), false),
        (Side::Old, Some(divider)) => (1, divider, true),
        (Side::New, Some(divider)) => (divider + 1, line.spans.len(), true),
        (_, None) => return None,
    };
    let code = start + 2..end.saturating_sub(usize::from(padded));
    (!code.is_empty()).then_some(code)
}

/// The code of every side `line` has: both columns of two, or the one.
pub(super) fn code_ranges(line: &Line) -> Vec<std::ops::Range<usize>> {
    let sides = match line.spans.iter().any(|span| span.content == "│") {
        true => vec![Side::Old, Side::New],
        false => vec![Side::Whole],
    };
    let mut ranges = Vec::new();
    for side in sides {
        let Some(range) = code_range(line, side) else { continue };
        ranges.push(range);
    }
    ranges
}

/// Tints the code on the picked side of the picked lines among `lines`, the
/// first of which is line `first` of the view: as an editor does, the line
/// numbers, the diff's sign and the blank past the end stay as they are.
pub(super) fn mark(lines: &mut [Line<'static>], first: usize, selection: Selection) {
    let picked = selection.lines();
    for (offset, line) in lines.iter_mut().enumerate() {
        if !picked.contains(&(first + offset)) {
            continue;
        }
        let Some(code) = code_range(line, selection.side) else { continue };
        for span in &mut line.spans[code] {
            span.style = span.style.patch(Style::new().bg(SELECTED));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;
    use ratatui::text::{Line, Span};

    #[test]
    fn a_selection_reads_top_down_whichever_way_it_was_dragged() {
        let up = Selection { anchor: 9, head: 4, side: Side::New };
        assert_eq!(up.lines(), 4..=9);
        let down = Selection { anchor: 4, head: 9, side: Side::New };
        assert_eq!(down.lines(), 4..=9);
    }

    #[test]
    fn the_side_is_the_column_the_press_fell_in() {
        // Two columns of 27 after a 4-wide indent: the divider is at 31.
        assert_eq!(side_at(true, 60, 10), Side::Old);
        assert_eq!(side_at(true, 60, 40), Side::New);
        assert_eq!(side_at(false, 60, 10), Side::Whole);
    }

    /// A row in two columns as `diff_view::split_line` lays it: an indent,
    /// then on each side the number, the sign, the code and the padding.
    fn pair() -> Line<'static> {
        let side = |sign: &'static str, code: &'static str| vec![Span::raw("    1 "), Span::raw(sign), Span::raw(code), Span::raw("   ")];
        let mut spans = vec![Span::raw("    ")];
        spans.extend(side("-", "a"));
        spans.push(Span::raw("│"));
        spans.extend(side("+", "b"));
        Line::from(spans)
    }

    fn tinted(line: &Line, index: usize) -> bool {
        line.spans[index].style == Style::new().bg(SELECTED)
    }

    #[test]
    fn only_the_code_of_the_picked_side_is_tinted() {
        let mut lines = vec![pair(), pair(), pair()];
        mark(&mut lines, 10, Selection { anchor: 11, head: 12, side: Side::New });
        assert!(!tinted(&lines[0], 8), "line 10 is not picked");
        assert!(tinted(&lines[1], 8), "the new side's code of line 11");
        let untouched = [0, 1, 2, 3, 4, 5, 6, 7, 9];
        assert!(untouched.iter().all(|index| !tinted(&lines[1], *index)), "not its number, sign or padding, nor the old side");
        mark(&mut lines, 10, Selection { anchor: 10, head: 10, side: Side::Old });
        assert!(tinted(&lines[0], 3) && !tinted(&lines[0], 1) && !tinted(&lines[0], 2) && !tinted(&lines[0], 4));
    }

    #[test]
    fn across_the_whole_width_the_number_and_sign_stay_plain() {
        // As `diff_view::unified_line`: the number, the sign, the code.
        let mut lines = vec![Line::from(vec![Span::raw("      1 "), Span::raw("+"), Span::raw("let"), Span::raw(" x")])];
        mark(&mut lines, 0, Selection { anchor: 0, head: 0, side: Side::Whole });
        assert!(!tinted(&lines[0], 0) && !tinted(&lines[0], 1));
        assert!(tinted(&lines[0], 2) && tinted(&lines[0], 3));
    }
}
