//! Cómo se pinta cada fila del panel de archivos: la del fichero, y las del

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

/// Pinta una fila: un fichero, o una línea del diff del que tenga abierto.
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
        // La carpeta, tenue y con su barra: es un rótulo, no algo que se abra.
        PaneRow::Dir(dir) => ListItem::new(Line::from(Span::styled(format!("{dir}/"), DIM))),
    }
}

/// Un comentario ya puesto: quién y qué, bajo su línea. El cuerpo va en una
/// sola línea —los saltos se comen la lista— y recortado, que un comentario
/// largo taparía el diff que explica.
fn comment_line(review: &ReviewState, comment: &Value) -> Line<'static> {
    // Resuelto: la marca de siempre y todo en gris, como un fichero ya
    // revisado. Sigue estando, que un hilo cerrado también se relee.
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
    // Cuándo se dijo: uno de hace un mes no pesa lo mismo que el de esta
    // mañana. Con el mismo formato corto que el historial de reviews.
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

/// La fila con su marca de comentar delante, sin descolocar el resto: el hueco
/// está siempre, con signo o sin él.
fn prefixed(marker: &'static str, line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::styled(marker, Style::new().fg(Color::Indexed(4)))];
    spans.extend(line.spans);
    Line::from(spans)
}

fn file_item<'a>(review: &ReviewState, file: &'a Value) -> ListItem<'a> {
    let status = file.get("status").and_then(Value::as_str).unwrap_or("?");
    let full = file.get("path").and_then(Value::as_str).unwrap_or("");
    // Con el árbol puesto, sin repetir la carpeta que ya está en su cabecera.
    let path = match review.tree {
        true => leaf(full),
        false => full,
    };
    let added = file.get("added").and_then(Value::as_i64).unwrap_or(0);
    let deleted = file.get("deleted").and_then(Value::as_i64).unwrap_or(0);
    let checkbox = if review.reviewed.contains(full) { "[x]" } else { "[ ]" };
    // El triángulo dice si el diff está desplegado, que es lo único que
    // distingue una fila abierta de una cerrada cuando el diff queda fuera de
    // pantalla.
    let caret = if review.is_expanded(full) { "▾" } else { "▸" };
    let indent = if review.tree { "  " } else { "" };
    ListItem::new(format!("{indent}{caret} {checkbox} {status}  {path}  +{added}/-{deleted}"))
}

/// Las filas del diff de un fichero ya partido, en el modo que esté puesto.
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

/// La barra de encima de la lista: la búsqueda y los cuatro filtros con su
/// recuento, como el escritorio. `f` cambiaba de filtro sin decir cuántos
/// ficheros había de cada tipo ni si quedaba una búsqueda puesta.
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

/// Dónde empieza y acaba cada chip en la barra, midiendo lo mismo que se
/// pinta: llevan el recuento dentro, así que su ancho cambia y una tabla de
/// posiciones fijas señalaría al de al lado.
pub(super) fn chip_ranges(review: &ReviewState) -> Vec<(u16, u16)> {
    let search = match review.file_search.is_empty() {
        true => "todos".to_string(),
        false => review.file_search.clone(),
    };
    // En caracteres, no en bytes: el `·` de la barra ocupa dos, y contarlo
    // como dos columnas señalaba al chip de al lado.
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

/// Un filtro con su recuento. El puesto va en vídeo inverso: en un terminal
/// sin ratón es lo único que dice cuál de los cuatro está actuando.
fn chip(filter: FileFilter, count: usize, active: bool) -> Span<'static> {
    let text = chip_text(filter, count);
    let style = match active {
        true => Style::new().add_modifier(ratatui::style::Modifier::REVERSED),
        false => DIM,
    };
    Span::styled(text, style)
}

/// Los tres botones del PR, con su tecla y su color: los mismos que el
/// escritorio pone bajo la caja de comentario.
pub(super) fn pr_buttons() -> Vec<(&'static str, char, Color)> {
    vec![
        (t("Enviar comentario"), 'a', Color::Indexed(4)),
        (t("Aprobar"), 'y', Color::Green),
        (t("Pedir cambios"), 'n', Color::Red),
    ]
}

/// Dónde empieza y acaba cada uno, y qué tecla pide.
pub(super) fn button_ranges() -> Vec<(u16, u16, char)> {
    let mut left = 0u16;
    pr_buttons()
        .into_iter()
        .map(|(label, key, _)| {
            let width = label.chars().count() as u16 + 6;
            let range = (left, left + width, key);
            left += width + 1;
            range
        })
        .collect()
}

pub(super) fn buttons_line() -> Line<'static> {
    let spans = pr_buttons()
        .into_iter()
        .flat_map(|(label, key, color)| {
            [
                Span::styled(format!(" {label} ({key}) "), Style::new().fg(color).bg(Color::Indexed(236))),
                Span::raw(" "),
            ]
        })
        .collect::<Vec<_>>();
    Line::from(spans)
}

/// Las filas que abre un comentario en curso, bajo la línea que comenta. En el
/// escritorio la caja sale ahí mismo: abajo del todo no se ve sobre qué línea
/// estás escribiendo, que es lo que hay que tener delante al escribirlo.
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

/// El `+` del escritorio: dice que esa línea admite comentario. Sólo con un PR
/// abierto, que es cuando hay dónde mandarlo.
/// Se calcula con lo que el dibujo ya tiene delante —la línea de esta fila y
/// el rango del frame— y no preguntándoselo otra vez al panel: cada pregunta
/// reconstruye las filas, y eso es reparsear todos los diffs abiertos por cada
/// línea que se pinta.
pub(super) fn comment_marker(marks: Marks, line: Option<u64>, selected: bool) -> &'static str {
    if !marks.has_pr {
        return "  ";
    }
    // Una franja para el bloque arrastrado, como el resaltado de GitHub: sin
    // ella no se ve hasta dónde llega lo que vas a comentar.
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

/// Lo que hace falta para marcar las filas, calculado una vez por frame.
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

/// Una fila de la lista agrupada: la carpeta, o un fichero suyo. Con sesenta
/// ficheros, una lista plana de rutas largas no dice de qué parte del proyecto
/// es cada cambio.
pub(super) enum TreeRow<'a> {
    Dir(String),
    File(&'a Value),
}

/// The files grouped by folder, by the core's rule (`bento_review::file_tree`)
/// that the desktop and the phone group with too.
pub(super) fn grouped<'a>(files: &[&'a Value]) -> Vec<TreeRow<'a>> {
    let paths: Vec<&str> = files.iter().map(|f| f.get("path").and_then(Value::as_str).unwrap_or("")).collect();
    bento_review::file_tree::tree(&paths)
        .into_iter()
        .filter_map(|entry| match entry {
            bento_review::file_tree::TreeEntry::Dir { name } => Some(TreeRow::Dir(name)),
            bento_review::file_tree::TreeEntry::File { index } => files.get(index as usize).copied().map(TreeRow::File),
        })
        .collect()
}

/// El nombre de un fichero sin la carpeta, que ya está en su cabecera.
pub(super) fn leaf(path: &str) -> &str {
    path.rsplit_once('/').map(|(_, name)| name).unwrap_or(path)
}
