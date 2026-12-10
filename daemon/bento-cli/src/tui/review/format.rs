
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

/// The status of the CI checks, one line per check. Without this you had to
/// go out to GitHub to know whether the PR was passing.
/// How CI is doing in one word (`review.pr_checks`), from the core's report
/// (`bento_review::pr::checks_report`), the one the desktop uses: the
/// desktop puts a `× CI` next to the title and the detail one click away.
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
        // What counts as a failure or as pending is decided by `bento_review::pr`,
        // the same criterion the panel uses: there used to be a third, different one here.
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

/// The comments anchored to a specific diff line, which are the ones that
/// actually get answered in a review.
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

/// Words the PR's thread (`review.pr_comments`, `bento_review::pr_discussion`)
/// as readable text, in the order the core gives it, each review with its
/// verdict.
pub(super) fn format_pr_comments(data: &Value) -> String {
    let mut out = String::new();
    for entry in data.as_array().map(Vec::as_slice).unwrap_or_default() {
        let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
        let verdict = match entry.get("decision").and_then(Value::as_str) {
            Some(decision) => format!(" ({decision})"),
            None => String::new(),
        };
        out.push_str(&format!("**{}**{verdict}\n{}\n\n", text("author"), text("body")));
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

// Diff rows are counted in `bento_review::diff_lines`, which is also what
// the desktop and the web use: a line number is what a comment is anchored
// to, and it has to be the same wherever you look from.
pub(super) use bento_review::diff_lines::{split_rows, DiffLine as DiffRow, DiffLineKind as DiffKind, SplitRow};

/// The diff as drawable rows. The git header (`diff --git`, `index`, the
/// `---`/`+++`) is left out: it isn't code, and the title already says which
/// file it is — the desktop panel doesn't show it either.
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

/// The folders inside `path`, with ".." in front when there's somewhere to
/// go up. Hidden ones left out: picking `.git` as a project is what nobody
/// wants, and they clutter the list.
pub(super) fn subdirs(path: &std::path::Path) -> Vec<String> {
    // Which folders and in what order is the core's (`bento_core::folders`).
    let mut rows = bento_core::folders::subfolders(path, false);
    if path.parent().is_some() {
        rows.insert(0, "..".to_string());
    }
    rows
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
/// whether it can still be asked a follow-up.
pub(super) fn checkpoint_row(cp: &Value) -> String {
    // What it is about is the core's (`checkpoints::about_of`).
    let about = cp.get("about").and_then(Value::as_str).unwrap_or("?");
    let when = cp.get("saved_at").and_then(Value::as_str).unwrap_or("");
    let resumable = cp.get("resumable").and_then(Value::as_bool).unwrap_or(false);
    let mark = if resumable { t(" · se puede seguir") } else { "" };
    // The branch moved since it was made: the report talks about other code.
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
        // The detail doesn't fit in a one-line band; what you need to see at
        // a glance is whether it can be approved or not.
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
        // The split view puts the old file on the left with its own
        // numbering: counting only the new one leaves that column without numbers.
        let rows = super::diff_rows("@@ -10,3 +20,3 @@\n contexto\n-vieja\n+nueva");

        assert_eq!((rows[1].old_no, rows[1].new_no), (Some(10), Some(20)), "el contexto está en las dos");
        assert_eq!((rows[2].old_no, rows[2].new_no), (Some(11), None), "la borrada sólo en la vieja");
        assert_eq!((rows[3].old_no, rows[3].new_no), (None, Some(21)), "la añadida sólo en la nueva");
    }

    #[test]
    fn a_replaced_line_shows_the_old_beside_the_new() {
        // A block of deletions followed by additions is a replacement: in two
        // columns they go paired, not one under the other.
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
        // Three out and one in: the two leftovers stay alone on the
        // left, without shifting what comes after.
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

    /// The thread is the core's (`bento_review::pr_discussion`): this only
    /// words it, in its order, with each review's verdict.
    #[test]
    fn format_pr_comments_words_the_core_thread_in_its_order() {
        let data = json!([
            { "author": "bob", "body": "nit: rename this", "time": "2026-01-01T00:00:00Z", "decision": null },
            { "author": "ada", "body": "lgtm", "time": "2026-01-02T00:00:00Z", "decision": "APPROVED" },
        ]);
        let text = format_pr_comments(&data);
        assert!(text.find("bob").unwrap() < text.find("ada").unwrap(), "oldest first, as given");
        assert!(text.contains("**ada** (APPROVED)\nlgtm"));
        assert!(text.contains("**bob**\nnit: rename this"));
    }

    #[test]
    fn format_pr_comments_handles_empty_lists() {
        assert_eq!(format_pr_comments(&json!([])), "(sin comentarios)\n");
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
        // What identifies the project is at the end: cutting from the left
        // leaves "…/roma/bento/daemon" instead of "/Users/romangomez/Desktop/roma".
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
        // GitHub leaves `line` null when the commented line no longer exists.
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
            "base": "main", "branch": "feat/x", "about": "feat/x",
            "saved_at": "2026-08-27T09:05:00Z", "resumable": true,
        });

        assert_eq!(checkpoint_row(&cp), "27/08 09:05 · feat/x · se puede seguir");
    }

    #[test]
    fn a_review_reads_as_what_the_core_says_it_is_about() {
        // `checkpoints::about_of` decides it; a branch here is not looked at.
        let cp = serde_json::json!({ "base": "main", "branch": "feat/x", "about": "main", "saved_at": "2026-08-27T09:05:00.123Z" });

        assert_eq!(checkpoint_row(&cp), "27/08 09:05 · main");
    }

    #[test]
    fn a_timestamp_that_is_not_the_stores_shape_is_left_alone() {
        let cp = serde_json::json!({ "base": "main", "about": "main", "saved_at": "hace un rato" });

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
        // GitHub anchors comments to the new version. The git header
        // doesn't show, so the first row is already the `@@`.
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

        // A deleted line is no longer in the new file.
        assert!(matches!(rows[2].kind, DiffKind::Removed));
        assert_eq!(rows[2].new_no, None);
        // And the git header doesn't even appear: `diff --git`, `index`, `---`, `+++`.
        assert!(!rows.iter().any(|r| r.text.starts_with("diff --git")));
        assert!(!rows.iter().any(|r| r.text.starts_with("+++")));
    }




}
