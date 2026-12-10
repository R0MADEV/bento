
use serde_json::Value;
use crate::i18n::{t, tf};


/// What each filter lets through is `bento_review::file_filter`'s, the rule
/// every client filters a review's files by; here only how they read.
pub(super) use bento_review::file_filter::FileFilter;

/// `f` goes to the next filter of those `offered`, round to the first.
pub(super) fn next_filter(current: FileFilter, offered: &[FileFilter]) -> FileFilter {
    let next = offered.iter().position(|filter| *filter == current).and_then(|at| offered.get(at + 1));
    next.or(offered.first()).copied().unwrap_or_default()
}

pub(super) fn filter_label(filter: FileFilter) -> &'static str {
    match filter {
        FileFilter::All => "All",
        FileFilter::Added => "Added",
        FileFilter::Modified => "Modified",
        FileFilter::Deleted => "Deleted",
        FileFilter::Commented => t("Comentados"),
    }
}

pub(super) fn next_agent(current: &str) -> String {
    bento_review::agents::next_id(current).to_string()
}

/// The same cycle for an optional extra pass, with desktop's "Ninguno" as an
/// extra stop: without it a secondary picked by accident could never be
/// cleared. Wrapping past the last agent lands back on None.
pub(super) fn next_optional_agent(current: Option<&str>) -> Option<String> {
    let ids = bento_review::agents::ids();
    match current {
        None => ids.first().map(|id| id.to_string()),
        Some(current) => {
            let last = ids.last().is_some_and(|id| *id == current);
            (!last).then(|| bento_review::agents::next_id(current).to_string())
        }
    }
}

/// El estado de los checks de CI, en una línea por check. Sin esto había que
/// salir a GitHub para saber si el PR pasaba.
/// Cómo va la CI en una palabra (`review.pr_checks`), por el informe del core
/// (`bento_review::pr::checks_report`), el que usa el escritorio: el
/// escritorio pone un `× CI` al lado del título y el detalle a un clic.
pub(super) fn checks_badge(data: &Value) -> String {
    let checks: Vec<bento_review::pr::PrCheck> = serde_json::from_value(data.clone()).unwrap_or_default();
    let report = bento_review::pr::checks_report(&checks);
    match report.failed {
        0 if report.total == 0 => t("sin CI").to_string(),
        0 => "✓ CI".to_string(),
        n => tf("✗ CI ({n} fallan)", &[("n", &n)]),
    }
}

pub(super) fn format_checks(data: &Value) -> String {
    let checks = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if checks.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n## Checks\n\n");
    for check in checks {
        let name = first_text(check, &["name", "workflowName", "context"]).unwrap_or("check");
        let state = first_text(check, &["conclusion", "state", "status"]).unwrap_or("").to_uppercase();
        // Qué cuenta como fallo o como pendiente lo decide `bento_review::pr`,
        // el mismo criterio que usa el panel: aquí había un tercero distinto.
        let verdict = bento_review::pr::check_verdict(&bento_review::pr::PrCheck {
            name: None,
            context: None,
            conclusion: check.get("conclusion").and_then(Value::as_str).map(str::to_string),
            state: check.get("state").and_then(Value::as_str).map(str::to_string),
            status: check.get("status").and_then(Value::as_str).map(str::to_string),
        });
        let mark = match verdict {
            bento_review::pr::CheckVerdict::Passed => "✓",
            bento_review::pr::CheckVerdict::Failed => "✗",
            bento_review::pr::CheckVerdict::Pending => "⟳",
        };
        out.push_str(&format!("- {mark} {name} ({state})\n"));
    }
    out
}

/// Los comentarios anclados a una línea concreta del diff, que son los que de
/// verdad se responden en una review.
pub(super) fn format_review_comments(data: &Value) -> String {
    let comments = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if comments.is_empty() {
        return String::new();
    }
    let mut out = format!("\n## {}\n\n", t("Comentarios en línea"));
    for c in comments {
        let path = c.get("path").and_then(Value::as_str).unwrap_or("?");
        let line = bento_review::pr::comment_line(c);
        let body = c.get("body").and_then(Value::as_str).unwrap_or("");
        let location = match line {
            Some(line) => format!("{path}:{line}"),
            None => path.to_string(),
        };
        out.push_str(&format!("**{}** · `{location}`\n{body}\n\n", author_of(c)));
    }
    out
}

/// The GitHub REST payload for a comment/review author. Both endpoints nest
/// it under `user`, unlike `gh pr view --json`, which nests it under `author`.
fn author_of(entry: &Value) -> &str {
    bento_review::pr::author_login(entry).unwrap_or("?")
}

/// Renders `{"comments": [...], "reviews": [...]}` (as returned by
/// `review.pr_comments`) as readable text — reviews first (they carry the
/// approve/request-changes verdict), then conversation comments, each
/// defaulting to `?`/empty for whatever fields an entry happens to lack.
pub(super) fn format_pr_comments(data: &Value) -> String {
    let mut out = String::new();
    for r in data.get("reviews").and_then(Value::as_array).into_iter().flatten() {
        let state = r.get("state").and_then(Value::as_str).unwrap_or("");
        let body = r.get("body").and_then(Value::as_str).unwrap_or("");
        out.push_str(&format!("**{}** ({state})\n{body}\n\n", author_of(r)));
    }
    for c in data.get("comments").and_then(Value::as_array).into_iter().flatten() {
        let body = c.get("body").and_then(Value::as_str).unwrap_or("");
        out.push_str(&format!("**{}**\n{body}\n\n", author_of(c)));
    }
    if out.is_empty() {
        out.push_str(t("(sin comentarios)\n"));
    }
    out
}

/// Fits a path into `max` columns by dropping leading segments — the sidebar
/// is ~40 columns, and clipping from the right left "/Users/romangomez/Desktop"
/// on screen, which is the half that says nothing about which project it is.
pub(super) fn short_path(path: &str, max: usize) -> String {
    if path.chars().count() <= max {
        return path.to_string();
    }
    let tail: String = path.chars().skip(path.chars().count().saturating_sub(max.saturating_sub(1))).collect();
    match tail.find('/') {
        Some(_) if max > 1 => format!("…{}", tail.trim_start_matches(|c| c != '/')),
        _ => String::new(),
    }
}

// Las filas del diff se cuentan en `bento_review::diff_lines`, que es lo que
// usan también el escritorio y el web: un número de línea es aquello a lo que
// se ancla un comentario, y tiene que ser el mismo se mire desde donde se mire.
pub(super) use bento_review::diff_lines::{split_rows, DiffLine as DiffRow, DiffLineKind as DiffKind, SplitRow};

/// El diff en filas pintables. La cabecera de git (`diff --git`, `index`, los
/// `---`/`+++`) se queda fuera: no es código, y el título ya dice qué fichero
/// es — el panel del escritorio tampoco la enseña.
pub(super) fn diff_rows(diff: &str) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    for row in bento_review::diff_lines::diff_lines(diff) {
        if row.kind == DiffKind::Header {
            continue;
        }
        rows.push(row);
    }
    rows
}

/// Las carpetas que hay dentro de `path`, con ".." delante cuando hay dónde
/// subir. Las ocultas fuera: elegir `.git` como proyecto no es lo que nadie
/// quiere, y ensucian la lista.
pub(super) fn subdirs(path: &std::path::Path) -> Vec<String> {
    let mut rows = visible_dirs(path);
    rows.sort();
    if path.parent().is_some() {
        rows.insert(0, "..".to_string());
    }
    rows
}

/// The folders right inside `path`, hidden ones left out; none when it
/// cannot be read.
fn visible_dirs(path: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(path) else { return Vec::new() };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        names.push(name);
    }
    names
}

/// The values that are strings, as owned text; the rest are skipped.
pub(super) fn strings(values: &[Value]) -> Vec<String> {
    let mut texts = Vec::new();
    for value in values {
        let Some(text) = value.as_str() else { continue };
        texts.push(text.to_string());
    }
    texts
}

/// The `path` of every value that has one, in order.
pub(super) fn paths<'a>(values: impl IntoIterator<Item = &'a Value>) -> Vec<String> {
    let mut paths = Vec::new();
    for value in values {
        let Some(path) = value.get("path").and_then(Value::as_str) else { continue };
        paths.push(path.to_string());
    }
    paths
}

/// The first of `keys` that `value` has as a string.
fn first_text<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        let Some(text) = value.get(*key).and_then(Value::as_str) else { continue };
        return Some(text);
    }
    None
}

/// One saved review, in a line: when it was made, what it is about, and
/// whether it can still be asked a follow-up. The branch reviewed wins over
/// the ref it is filed under — that is what the reader recognises.
pub(super) fn checkpoint_row(cp: &Value) -> String {
    let about = cp
        .get("branch")
        .and_then(Value::as_str)
        .filter(|branch| !branch.is_empty())
        .or_else(|| cp.get("base").and_then(Value::as_str))
        .unwrap_or("?");
    let when = cp.get("saved_at").and_then(Value::as_str).unwrap_or("");
    let resumable = cp.get("resumable").and_then(Value::as_bool).unwrap_or(false);
    let mark = if resumable { t(" · se puede seguir") } else { "" };
    // La rama se movió desde que se hizo: el informe habla de otro código.
    let stale = match cp.get("stale").and_then(Value::as_bool).unwrap_or(false) {
        true => t(" · desfasada"),
        false => "",
    };
    format!("{} · {about}{mark}{stale}", short_timestamp(when))
}

/// `2026-08-27T09:00:00Z` → `27/08 09:00`. Only the shape the store writes is
/// shortened; anything else is left alone rather than sliced into nonsense.
pub(super) fn short_timestamp(saved_at: &str) -> String {
    let Some((date, time)) = saved_at.split_once('T') else { return saved_at.to_string() };
    let parts: Vec<&str> = date.split('-').collect();
    let [_, month, day] = parts[..] else { return saved_at.to_string() };
    match time.len() >= 5 {
        true => format!("{day}/{month} {}", &time[..5]),
        false => saved_at.to_string(),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_ci_badge_counts_what_failed() {
        // El detalle no cabe en una franja de una línea; lo que hay que ver de
        // un vistazo es si se puede aprobar o no.
        let checks = serde_json::json!([
            { "name": "jenkins", "state": "ERROR" },
            { "name": "cypress", "conclusion": "FAILURE" },
            { "name": "build", "conclusion": "SUCCESS" },
        ]);

        assert_eq!(super::checks_badge(&checks), "✗ CI (2 fallan)");
        assert_eq!(super::checks_badge(&serde_json::json!([{ "name": "build", "conclusion": "SUCCESS" }])), "✓ CI");
        assert_eq!(super::checks_badge(&Value::Null), "sin CI", "un PR sin CI no es un PR roto");
    }

    #[test]
    fn a_row_carries_the_line_it_had_before_and_the_one_it_has_now() {
        // La vista partida pone el fichero viejo a la izquierda con su propia
        // numeración: contar sólo la nueva deja esa columna sin números.
        let rows = super::diff_rows("@@ -10,3 +20,3 @@\n contexto\n-vieja\n+nueva");

        assert_eq!((rows[1].old_no, rows[1].new_no), (Some(10), Some(20)), "el contexto está en las dos");
        assert_eq!((rows[2].old_no, rows[2].new_no), (Some(11), None), "la borrada sólo en la vieja");
        assert_eq!((rows[3].old_no, rows[3].new_no), (None, Some(21)), "la añadida sólo en la nueva");
    }

    #[test]
    fn a_replaced_line_shows_the_old_beside_the_new() {
        // Un bloque de borradas seguido de añadidas es una sustitución: en dos
        // columnas van emparejadas, no una debajo de otra.
        let rows = super::split_rows(super::diff_rows("@@ -1,2 +1,2 @@\n-antes\n+después"));

        let pair = &rows[1];
        assert_eq!(pair.left.as_ref().map(|r| r.text.as_str()), Some("antes"));
        assert_eq!(pair.right.as_ref().map(|r| r.text.as_str()), Some("después"));
    }

    #[test]
    fn an_added_line_leaves_the_old_side_empty() {
        let rows = super::split_rows(super::diff_rows("@@ -1,1 +1,2 @@\n uno\n+dos"));

        assert!(rows[1].left.is_some() && rows[1].right.is_some(), "el contexto va en las dos");
        assert!(rows[2].left.is_none(), "lo que se añadió no estaba en el fichero viejo");
        assert_eq!(rows[2].right.as_ref().map(|r| r.text.as_str()), Some("dos"));
    }

    #[test]
    fn more_removed_than_added_still_pairs_row_by_row() {
        // Tres fuera y una dentro: las dos sobrantes se quedan solas a la
        // izquierda, sin desplazar lo que venga después.
        let rows = super::split_rows(super::diff_rows("@@ -1,3 +1,1 @@\n-a\n-b\n-c\n+d\n fin"));

        assert_eq!(rows.len(), 5, "cabecera, tres pares y el contexto");
        assert_eq!(rows[1].right.as_ref().map(|r| r.text.as_str()), Some("d"));
        assert!(rows[2].right.is_none() && rows[3].right.is_none());
        assert!(rows[4].left.is_some() && rows[4].right.is_some());
    }
    use super::*;
    use serde_json::json;

    #[test]
    fn next_agent_cycles_claude_codex_opencode_and_back() {
        assert_eq!(next_agent("claude"), "codex");
        assert_eq!(next_agent("codex"), "opencode");
        assert_eq!(next_agent("opencode"), "claude");
    }

    #[test]
    fn an_optional_pass_cycles_through_none_so_it_can_be_unset_again() {
        // Desktop's "Ninguno" has to be reachable, or a secondary picked by
        // accident could never be cleared.
        assert_eq!(next_optional_agent(None), Some("claude".to_string()));
        assert_eq!(next_optional_agent(Some("claude")), Some("codex".to_string()));
        assert_eq!(next_optional_agent(Some("codex")), Some("opencode".to_string()));
        assert_eq!(next_optional_agent(Some("opencode")), None);
    }

    #[test]
    fn next_agent_defaults_to_first_for_an_unknown_value() {
        assert_eq!(next_agent("bogus"), "codex");
    }

    #[test]
    fn format_pr_comments_lists_reviews_before_comments() {
        let data = json!({
            "reviews": [{ "user": { "login": "ada" }, "state": "APPROVED", "body": "lgtm" }],
            "comments": [{ "user": { "login": "bob" }, "body": "nit: rename this" }],
        });
        let text = format_pr_comments(&data);
        let review_pos = text.find("ada").unwrap();
        let comment_pos = text.find("bob").unwrap();
        assert!(review_pos < comment_pos);
        assert!(text.contains("APPROVED"));
        assert!(text.contains("nit: rename this"));
    }

    #[test]
    fn format_pr_comments_handles_empty_lists() {
        let data = json!({ "reviews": [], "comments": [] });
        assert_eq!(format_pr_comments(&data), "(sin comentarios)\n");
    }

    #[test]
    fn f_walks_the_filters_offered_round_to_the_first() {
        let four = [FileFilter::All, FileFilter::Added, FileFilter::Modified, FileFilter::Deleted];
        assert_eq!(next_filter(FileFilter::All, &four), FileFilter::Added);
        assert_eq!(next_filter(FileFilter::Deleted, &four), FileFilter::All);
        let five = [four.as_slice(), &[FileFilter::Commented]].concat();
        assert_eq!(next_filter(FileFilter::Deleted, &five), FileFilter::Commented);
        assert_eq!(next_filter(FileFilter::Commented, &four), FileFilter::All, "one no longer offered starts over");
    }

    #[test]
    fn short_path_keeps_a_path_that_fits() {
        assert_eq!(short_path("/a/b/c", 20), "/a/b/c");
    }

    #[test]
    fn short_path_keeps_the_tail_of_a_long_path() {
        // Lo que identifica el proyecto está al final: cortar por la izquierda
        // deja "…/roma/bento/daemon" en vez de "/Users/romangomez/Desktop/roma".
        assert_eq!(short_path("/Users/ana/Desktop/roma/bento/daemon", 20), "…/roma/bento/daemon");
    }

    #[test]
    fn short_path_handles_a_width_smaller_than_the_ellipsis() {
        assert_eq!(short_path("/a/b/c", 0), "");
    }

    #[test]
    fn checks_are_listed_with_their_result() {
        let data = json!([
            { "name": "build", "conclusion": "SUCCESS" },
            { "name": "test", "conclusion": "FAILURE" },
            { "workflowName": "deploy", "status": "IN_PROGRESS" },
        ]);
        let text = format_checks(&data);
        assert!(text.contains("✓ build"));
        assert!(text.contains("✗ test"));
        assert!(text.contains("⟳ deploy"));
    }

    #[test]
    fn checks_say_nothing_when_the_pr_has_none() {
        assert_eq!(format_checks(&json!([])), "");
    }

    #[test]
    fn inline_comments_show_where_they_are_anchored() {
        let data = json!([{ "user": { "login": "ada" }, "path": "src/a.rs", "line": 42, "body": "esto sobra" }]);
        let text = format_review_comments(&data);
        assert!(text.contains("ada"));
        assert!(text.contains("src/a.rs:42"));
        assert!(text.contains("esto sobra"));
    }

    #[test]
    fn an_inline_comment_on_deleted_code_falls_back_to_the_file() {
        // GitHub deja `line` a null cuando la línea comentada ya no existe.
        let data = json!([{ "user": { "login": "ada" }, "path": "src/a.rs", "line": null, "body": "x" }]);
        assert!(format_review_comments(&data).contains("`src/a.rs`"));
    }

    #[test]
    fn a_review_of_code_that_moved_says_so() {
        let cp = serde_json::json!({
            "base": "main", "branch": "feat/x", "saved_at": "2026-08-27T09:05:00Z", "stale": true,
        });

        assert!(checkpoint_row(&cp).contains("desfasada"));
    }

    #[test]
    fn a_saved_review_reads_as_when_and_what_it_was_about() {
        let cp = serde_json::json!({
            "base": "main", "branch": "feat/x",
            "saved_at": "2026-08-27T09:05:00Z", "resumable": true,
        });

        assert_eq!(checkpoint_row(&cp), "27/08 09:05 · feat/x · se puede seguir");
    }

    #[test]
    fn a_review_of_the_working_tree_falls_back_to_the_ref_it_is_filed_under() {
        let cp = serde_json::json!({ "base": "main", "saved_at": "2026-08-27T09:05:00.123Z" });

        assert_eq!(checkpoint_row(&cp), "27/08 09:05 · main");
    }

    #[test]
    fn a_timestamp_that_is_not_the_stores_shape_is_left_alone() {
        let cp = serde_json::json!({ "base": "main", "saved_at": "hace un rato" });

        assert_eq!(checkpoint_row(&cp), "hace un rato · main");
    }

    const DIFF: &str = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -10,4 +10,5 @@ fn cosa() {
 contexto
-lo viejo
+lo nuevo
+otra mas
 final
";

    #[test]
    fn a_comment_lands_on_the_line_of_the_new_file() {
        // GitHub ancla los comentarios a la versión nueva. La cabecera de git
        // no sale, así que la primera fila ya es el `@@`.
        let rows = diff_rows(DIFF);

        assert!(matches!(rows[0].kind, DiffKind::Hunk));
        assert_eq!(rows[1].new_no, Some(10), "el contexto");
        assert_eq!(rows[3].new_no, Some(11), "la añadida");
        assert_eq!(rows[4].new_no, Some(12));
        assert_eq!(rows[5].new_no, Some(13), "el contexto de después");
    }

    #[test]
    fn there_is_nothing_to_comment_on_a_removed_line_or_a_header() {
        let rows = diff_rows(DIFF);

        // Una línea borrada ya no está en el fichero nuevo.
        assert!(matches!(rows[2].kind, DiffKind::Removed));
        assert_eq!(rows[2].new_no, None);
        // Y la cabecera de git ni aparece: `diff --git`, `index`, `---`, `+++`.
        assert!(!rows.iter().any(|r| r.text.starts_with("diff --git")));
        assert!(!rows.iter().any(|r| r.text.starts_with("+++")));
    }




}
