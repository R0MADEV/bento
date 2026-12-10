//! A diff's lines as the panels paint them: unified or in two columns, with
//! line numbers, the added / removed tint and the code's own colours. Review
//! and Tasks both draw their diffs with these, so the two read alike.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use bento_review::diff_lines::{DiffLine as DiffRow, DiffLineKind as DiffKind, SplitRow};
use super::review::syntax::tokens;

const DIM: Style = Style::new().fg(Color::Indexed(8));

/// A line's color according to what happened to it. Background as well as text:
/// that is what lets you see at a glance where a hunk starts and ends without
/// reading the first character of each line.
fn kind_style(kind: DiffKind) -> Style {
    // A tint, not a block of color: the desktop puts that green and that red
    // at eight percent and the code reads on top with its own colors. Solid,
    // they swallow the highlighting and the whole line turns green.
    const ADDED: Color = Color::Rgb(21, 32, 21);
    const REMOVED: Color = Color::Rgb(37, 21, 22);

    // And no text color: the highlighting sets it, as on the desktop, where
    // the green of an added line only shows in the background and the sign. With
    // green text too, the whole file reads in one color.
    match kind {
        DiffKind::Added => Style::new().bg(ADDED),
        DiffKind::Removed => Style::new().bg(REMOVED),
        DiffKind::Hunk | DiffKind::Header => Style::new().fg(Color::Indexed(4)),
        DiffKind::Context => Style::default(),
    }
}

/// The color of the `+` or `-` that opens the line: that does say at a glance
/// what happened to it, and it's the only thing that needs painting.
fn sign_style(kind: DiffKind, base: Style) -> Style {
    match kind {
        DiffKind::Added => base.fg(Color::Rgb(158, 206, 106)),
        DiffKind::Removed => base.fg(Color::Rgb(247, 118, 110)),
        _ => base,
    }
}

/// The diff full width, indented under its file and with the new line's
/// number. `left` is how many characters of code are panned out of sight; the
/// number and the sign stay put.
pub(in crate::tui) fn unified_line(row: &DiffRow, path: &str, left: usize) -> Line<'static> {
    let gutter = match row.new_no {
        Some(line) => format!("  {line:>5} "),
        None => "        ".to_string(),
    };
    let mut spans = vec![Span::styled(gutter, DIM)];
    spans.extend(code_spans(&marked(row), path, kind_style(row.kind), row.kind, left));
    Line::from(spans)
}

/// The row's code with its diff marker back in front: the shared rows drop it,
/// and here it is what's painted (green `+`, red `-`) to say what happened.
fn marked(row: &DiffRow) -> String {
    let marker = match row.kind {
        DiffKind::Added => "+",
        DiffKind::Removed => "-",
        DiffKind::Context => " ",
        DiffKind::Hunk | DiffKind::Header => "",
    };
    format!("{marker}{}", row.text)
}

/// The code with its colors over the line's background: the green and red
/// say what happened to the line, and the highlighting, what it says. A file
/// reads the same as on the desktop, which uses these same words.
/// Highlighted whole and only then panned by `left`, so a token cut at the
/// edge keeps its colour.
fn code_spans(text: &str, path: &str, base: Style, kind: DiffKind, left: usize) -> Vec<Span<'static>> {
    let Some((sign, code)) = split_sign(text) else {
        return vec![Span::styled(text.to_string(), base)];
    };
    let mut code_spans = Vec::new();
    for (colour, piece) in tokens(code, path) {
        // The line sets the background —green for added, red for removed—; the
        // highlighting only changes the text. With no recognized color, the line's.
        let style = match colour {
            Some(colour) => base.fg(colour),
            None => base,
        };
        code_spans.push(Span::styled(piece, style));
    }
    let mut spans = vec![Span::styled(sign.to_string(), sign_style(kind, base))];
    spans.extend(skip_chars(code_spans, left));
    spans
}

/// The spans with their first `skip` characters dropped.
fn skip_chars(spans: impl IntoIterator<Item = Span<'static>>, mut skip: usize) -> Vec<Span<'static>> {
    let mut kept = Vec::new();
    for span in spans {
        let count = span.content.chars().count();
        if skip >= count {
            skip -= count;
            continue;
        }
        let rest: String = span.content.chars().skip(skip).collect();
        skip = 0;
        kept.push(Span::styled(rest, span.style));
    }
    kept
}

/// The spans cut to exactly `width` characters, padded in `fill`'s style.
fn fit_spans(spans: Vec<Span<'static>>, width: usize, fill: Style) -> Vec<Span<'static>> {
    let mut room = width;
    let mut fitted = Vec::new();
    for span in spans {
        if room == 0 {
            break;
        }
        let taken: String = span.content.chars().take(room).collect();
        room -= taken.chars().count();
        fitted.push(Span::styled(taken, span.style));
    }
    fitted.push(Span::styled(" ".repeat(room), fill));
    fitted
}

/// The `+`, `-` or space every diff line starts with. A hunk header
/// (`@@`) carries none and is left as is.
fn split_sign(text: &str) -> Option<(&str, &str)> {
    let first = text.chars().next()?;
    match first {
        '+' | '-' | ' ' => Some(text.split_at(1)),
        _ => None,
    }
}


/// The diff in two columns. A hunk header belongs to neither of them,
/// so it goes full width.
pub(in crate::tui) fn split_line(row: &SplitRow, width: u16, path: &str, left: usize) -> Line<'static> {
    let is_hunk = matches!(row.left.as_ref().map(|r| r.kind), Some(DiffKind::Hunk));
    if is_hunk {
        let header = row.left.as_ref().expect("la cabecera está en los dos lados");
        return unified_line(header, path, 0);
    }
    // Minus the separator, and minus the indent that aligns with the unified view.
    let half = usize::from(width.saturating_sub(5)) / 2;
    let mut spans = vec![Span::raw("    ")];
    spans.extend(half_spans(row.left.as_ref(), half, true, (path, left)));
    spans.push(Span::styled("│", DIM));
    spans.extend(half_spans(row.right.as_ref(), half, false, (path, left)));
    Line::from(spans)
}

/// One half: its line number and its text, clipped to the column width
/// so a long side doesn't push the other off screen.
fn half_spans(row: Option<&DiffRow>, width: usize, old_side: bool, (path, left): (&str, usize)) -> Vec<Span<'static>> {
    let Some(row) = row else {
        return vec![Span::raw(" ".repeat(width))];
    };
    let number = if old_side { row.old_no } else { row.new_no };
    let gutter = match number {
        Some(line) => format!("{line:>5} "),
        None => "      ".to_string(),
    };
    let room = width.saturating_sub(gutter.chars().count());
    let base = kind_style(row.kind);
    let mut spans = vec![Span::styled(gutter, DIM)];
    spans.extend(fit_spans(code_spans(&marked(row), path, base, row.kind, left), room, base));
    spans
}

/// The text in exactly `width` columns: cut if too long, padded if
/// short — the padding is what paints the line's background to the edge.
pub(in crate::tui) fn fit(text: &str, width: usize) -> String {
    let mut out: String = text.chars().take(width).collect();
    let painted = out.chars().count();
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(painted)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_review::diff_lines::{diff_lines, split_rows};

    const PATCH: &str = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-const first = 1\n+const later = 2\n";

    fn rows() -> Vec<DiffRow> {
        let mut rows = Vec::new();
        for row in diff_lines(PATCH) {
            if row.kind == DiffKind::Header {
                continue;
            }
            rows.push(row);
        }
        rows
    }

    #[test]
    fn panned_one_column_keeps_its_number_and_sign() {
        let added = rows().into_iter().find(|row| row.kind == DiffKind::Added).unwrap();
        assert_eq!(unified_line(&added, "a.ts", 6).to_string(), "      1 +later = 2");
    }

    #[test]
    fn panned_two_columns_keep_their_numbers_and_the_divider_in_place() {
        let pair = split_rows(rows()).into_iter().find(|row| row.left.as_ref().is_some_and(|r| r.kind == DiffKind::Removed)).unwrap();
        let still = split_line(&pair, 45, "a.ts", 0).to_string();
        let panned = split_line(&pair, 45, "a.ts", 6).to_string();
        assert_eq!(panned.find('│'), still.find('│'), "{still}\n{panned}");
        assert_eq!(panned.chars().count(), still.chars().count());
        assert!(panned.contains("    1 -first = 1") && panned.contains("    1 +later = 2"), "{panned}");
    }

    #[test]
    fn a_hunk_heading_does_not_pan() {
        let hunk = rows().into_iter().find(|row| row.kind == DiffKind::Hunk).unwrap();
        assert_eq!(unified_line(&hunk, "a.ts", 6).to_string(), unified_line(&hunk, "a.ts", 0).to_string());
    }
}
