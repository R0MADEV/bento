//! A diff's lines as the panels paint them: unified or in two columns, with
//! line numbers, the added / removed tint and the code's own colours. Review
//! and Tasks both draw their diffs with these, so the two read alike.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use bento_review::diff_lines::{DiffLine as DiffRow, DiffLineKind as DiffKind, SplitRow};
use super::review::syntax::tokens;

const DIM: Style = Style::new().fg(Color::Indexed(8));

/// El color de una línea según lo que le pasó. Fondo además de letra: es lo
/// que deja ver de un vistazo dónde empieza y acaba un bloque sin leer el
/// primer carácter de cada línea.
fn kind_style(kind: DiffKind) -> Style {
    // Un tinte, no un bloque de color: el escritorio pone ese verde y ese rojo
    // al ocho por ciento y encima se lee el código con sus colores. En sólido
    // se comen el resaltado y la línea entera queda verde.
    const ADDED: Color = Color::Rgb(21, 32, 21);
    const REMOVED: Color = Color::Rgb(37, 21, 22);

    // Y sin color de letra: lo pone el resaltado, como en el escritorio, donde
    // el verde de una línea añadida sólo se ve en el fondo y en el signo. Con
    // la letra verde también, el fichero entero se lee de un color.
    match kind {
        DiffKind::Added => Style::new().bg(ADDED),
        DiffKind::Removed => Style::new().bg(REMOVED),
        DiffKind::Hunk | DiffKind::Header => Style::new().fg(Color::Indexed(4)),
        DiffKind::Context => Style::default(),
    }
}

/// El color del `+` o del `-` que abre la línea: eso sí dice de un vistazo qué
/// pasó con ella, y es lo único que hace falta pintar.
fn sign_style(kind: DiffKind, base: Style) -> Style {
    match kind {
        DiffKind::Added => base.fg(Color::Rgb(158, 206, 106)),
        DiffKind::Removed => base.fg(Color::Rgb(247, 118, 110)),
        _ => base,
    }
}

/// El diff a lo ancho, sangrado bajo su fichero y con el número de la línea
/// nueva. `left` is how many characters of code are panned out of sight; the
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

/// El código con sus colores encima del fondo de la línea: el verde y el rojo
/// dicen qué pasó con la línea, y el resaltado, qué dice. Un fichero se lee
/// igual que en el escritorio, que usa estas mismas palabras.
/// Highlighted whole and only then panned by `left`, so a token cut at the
/// edge keeps its colour.
fn code_spans(text: &str, path: &str, base: Style, kind: DiffKind, left: usize) -> Vec<Span<'static>> {
    let Some((sign, code)) = split_sign(text) else {
        return vec![Span::styled(text.to_string(), base)];
    };
    let mut code_spans = Vec::new();
    for (colour, piece) in tokens(code, path) {
        // El fondo lo pone la línea —verde lo añadido, rojo lo quitado—; el
        // resaltado sólo cambia la letra. Sin color reconocido, la de la línea.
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

/// El `+`, el `-` o el espacio con el que empieza toda línea de un diff. La
/// cabecera de un bloque (`@@`) no lleva ninguno y se deja como está.
fn split_sign(text: &str) -> Option<(&str, &str)> {
    let first = text.chars().next()?;
    match first {
        '+' | '-' | ' ' => Some(text.split_at(1)),
        _ => None,
    }
}


/// El diff en dos columnas. La cabecera de un bloque no pertenece a ninguna de
/// las dos, así que va a lo ancho.
pub(in crate::tui) fn split_line(row: &SplitRow, width: u16, path: &str, left: usize) -> Line<'static> {
    let is_hunk = matches!(row.left.as_ref().map(|r| r.kind), Some(DiffKind::Hunk));
    if is_hunk {
        let header = row.left.as_ref().expect("la cabecera está en los dos lados");
        return unified_line(header, path, 0);
    }
    // Menos el separador, y menos el sangrado que alinea con el unificado.
    let half = usize::from(width.saturating_sub(5)) / 2;
    let mut spans = vec![Span::raw("    ")];
    spans.extend(half_spans(row.left.as_ref(), half, true, (path, left)));
    spans.push(Span::styled("│", DIM));
    spans.extend(half_spans(row.right.as_ref(), half, false, (path, left)));
    Line::from(spans)
}

/// Una mitad: su número de línea y su texto, recortados al ancho de la columna
/// para que un lado largo no empuje al otro fuera de la pantalla.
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

/// El texto en exactamente `width` columnas: cortado si sobra, rellenado si
/// falta — el relleno es lo que pinta el fondo de la línea hasta el borde.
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
