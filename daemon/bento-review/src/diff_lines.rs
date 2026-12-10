//! A patch as numbered lines, and those lines paired in two columns. Every
//! client draws diffs from this — desktop, web and the CLI's TUI — so a line
//! number means the same everywhere: it is what a review comment is anchored
//! to, and two counts that disagree put a comment on the wrong line.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum DiffLineKind {
    /// Git's own lines before a file's first hunk: `diff --git`, `index`, `---`, `+++`...
    Header,
    Hunk,
    Context,
    Added,
    Removed,
}

/// One line of a patch. `text` is the code without its `+`/`-`/` ` marker
/// (header and hunk lines are kept whole); each side is numbered only on the
/// lines it has, so a removed line has no `new_no` and an added one no `old_no`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct DiffLine {
    pub kind: DiffLineKind,
    /// The file's path after the change (what GitHub anchors comments to).
    pub file: String,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub old_no: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub new_no: Option<u64>,
    pub text: String,
}

/// A row of the two-column view: the old file left, the new one right. A
/// change pairs what was with what replaced it; anything else (header, hunk,
/// context) is the same line on both sides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct SplitRow {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

pub fn diff_lines(patch: &str) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    let mut file = String::new();
    let mut old_no = 0u64;
    let mut new_no = 0u64;
    let mut in_hunk = false;
    for raw in patch.lines() {
        let mut push = |kind, old: Option<u64>, new: Option<u64>, text: &str| {
            lines.push(DiffLine { kind, file: file.clone(), old_no: old, new_no: new, text: text.to_string() });
        };
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            file = new_path(rest);
            in_hunk = false;
            lines.push(DiffLine { kind: DiffLineKind::Header, file: file.clone(), old_no: None, new_no: None, text: raw.to_string() });
            continue;
        }
        if let Some((old_start, new_start)) = hunk_start(raw) {
            old_no = old_start;
            new_no = new_start;
            in_hunk = true;
            push(DiffLineKind::Hunk, None, None, raw);
            continue;
        }
        if !in_hunk {
            push(DiffLineKind::Header, None, None, raw);
            continue;
        }
        // Inside a hunk every real line has a marker. `\` is git's "No newline
        // at end of file" note, which is about the line before, not a line.
        let Some(marker) = raw.chars().next() else { continue };
        let code = &raw[marker.len_utf8()..];
        match marker {
            '-' => { push(DiffLineKind::Removed, Some(old_no), None, code); old_no += 1; }
            '+' => { push(DiffLineKind::Added, None, Some(new_no), code); new_no += 1; }
            ' ' => { push(DiffLineKind::Context, Some(old_no), Some(new_no), code); old_no += 1; new_no += 1; }
            _ => {}
        }
    }
    lines
}

pub fn split_rows(lines: Vec<DiffLine>) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    let mut removed: Vec<DiffLine> = Vec::new();
    let mut added: Vec<DiffLine> = Vec::new();
    for line in lines {
        match line.kind {
            DiffLineKind::Removed => removed.push(line),
            DiffLineKind::Added => added.push(line),
            // Anything else ends the change block being gathered.
            _ => {
                pair_up(&mut removed, &mut added, &mut rows);
                rows.push(SplitRow { left: Some(line.clone()), right: Some(line) });
            }
        }
    }
    pair_up(&mut removed, &mut added, &mut rows);
    rows
}

fn pair_up(removed: &mut Vec<DiffLine>, added: &mut Vec<DiffLine>, rows: &mut Vec<SplitRow>) {
    let pairs = removed.len().max(added.len());
    let mut lefts = removed.drain(..);
    let mut rights = added.drain(..);
    for _ in 0..pairs {
        rows.push(SplitRow { left: lefts.next(), right: rights.next() });
    }
}

/// `a/<old> b/<new>` → `<new>`.
fn new_path(paths: &str) -> String {
    paths.rsplit_once(" b/").map(|(_, new)| new.to_string()).unwrap_or_default()
}

/// The first old and new line a `@@ -a,b +c,d @@` covers.
fn hunk_start(line: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let new = rest.split([' ', ',']).next()?;
    let first = |range: &str| range.split(',').next()?.parse().ok();
    Some((first(old)?, first(new)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "\
diff --git a/x.ts b/x.ts
index 1..2 100644
--- a/x.ts
+++ b/x.ts
@@ -10,4 +10,5 @@ fn
 keep
-old a
-old b
+new a
+new b
+new c
 tail
";

    fn line(kind: DiffLineKind, file: &str, old_no: Option<u64>, new_no: Option<u64>, text: &str) -> DiffLine {
        DiffLine { kind, file: file.into(), old_no, new_no, text: text.into() }
    }

    #[test]
    fn the_file_header_is_kept_and_names_the_file() {
        let lines = diff_lines(PATCH);
        let mut headers: Vec<&str> = Vec::new();
        for l in &lines {
            if l.kind != DiffLineKind::Header {
                continue;
            }
            headers.push(l.text.as_str());
        }
        assert_eq!(headers, ["diff --git a/x.ts b/x.ts", "index 1..2 100644", "--- a/x.ts", "+++ b/x.ts"]);
        assert!(lines.iter().all(|l| l.file == "x.ts"));
    }

    #[test]
    fn each_side_counts_only_its_own_lines_and_the_marker_is_dropped() {
        let code: Vec<DiffLine> = diff_lines(PATCH).into_iter().filter(|l| l.kind != DiffLineKind::Header).collect();
        assert_eq!(code, [
            line(DiffLineKind::Hunk, "x.ts", None, None, "@@ -10,4 +10,5 @@ fn"),
            line(DiffLineKind::Context, "x.ts", Some(10), Some(10), "keep"),
            line(DiffLineKind::Removed, "x.ts", Some(11), None, "old a"),
            line(DiffLineKind::Removed, "x.ts", Some(12), None, "old b"),
            line(DiffLineKind::Added, "x.ts", None, Some(11), "new a"),
            line(DiffLineKind::Added, "x.ts", None, Some(12), "new b"),
            line(DiffLineKind::Added, "x.ts", None, Some(13), "new c"),
            line(DiffLineKind::Context, "x.ts", Some(13), Some(14), "tail"),
        ]);
    }

    /// A removed `-- comment` (SQL, Lua) reads `--- comment` in the patch: it
    /// is code, not a file header, once inside a hunk.
    #[test]
    fn a_removed_line_that_starts_with_dashes_is_code() {
        let lines = diff_lines("diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1 +1 @@\n--- note\n+++ total\n");
        let code: Vec<(DiffLineKind, &str)> = lines[4..].iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(code, [(DiffLineKind::Removed, "-- note"), (DiffLineKind::Added, "++ total")]);
    }

    #[test]
    fn the_no_newline_marker_is_not_a_line() {
        let lines = diff_lines("@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[2].new_no, Some(1));
    }

    #[test]
    fn an_empty_context_line_inside_a_hunk_is_kept() {
        let lines = diff_lines("@@ -1,2 +1,2 @@\n \n a\n");
        assert_eq!(lines[1], line(DiffLineKind::Context, "", Some(1), Some(1), ""));
        assert_eq!(lines[2].old_no, Some(2));
    }

    #[test]
    fn each_file_of_a_multi_file_patch_is_named_and_numbered_on_its_own() {
        let two = format!("{PATCH}diff --git a/y.ts b/y.ts\n--- a/y.ts\n+++ b/y.ts\n@@ -1 +1 @@\n-y\n+z\n");
        let lines = diff_lines(&two);
        let last = lines.last().expect("lines");
        assert_eq!(*last, line(DiffLineKind::Added, "y.ts", None, Some(1), "z"));
        let y_headers = lines.iter().filter(|l| l.file == "y.ts" && l.kind == DiffLineKind::Header).count();
        assert_eq!(y_headers, 3, "the second file's header is header, not a removed line");
    }

    #[test]
    fn a_renamed_file_is_named_by_its_new_path() {
        let lines = diff_lines("diff --git a/old name.ts b/new name.ts\nsimilarity index 90%\n");
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.file == "new name.ts"));
    }

    #[test]
    fn a_change_block_pairs_removed_with_added_and_leaves_the_short_side_empty() {
        let rows = split_rows(diff_lines(PATCH));
        let mut pairs: Vec<(Option<&str>, Option<&str>)> = Vec::new();
        for r in &rows {
            let is_change = r.left.as_ref().is_none_or(|l| l.kind == DiffLineKind::Removed);
            if !is_change {
                continue;
            }
            pairs.push((r.left.as_ref().map(|l| l.text.as_str()), r.right.as_ref().map(|l| l.text.as_str())));
        }
        assert_eq!(pairs, [(Some("old a"), Some("new a")), (Some("old b"), Some("new b")), (None, Some("new c"))]);
    }

    #[test]
    fn rows_that_are_not_a_change_sit_on_both_sides() {
        let rows = split_rows(diff_lines(PATCH));
        assert_eq!(rows.len(), 4 + 1 + 1 + 3 + 1, "4 header, hunk, keep, 3 change rows, tail");
        let tail = rows.last().expect("rows");
        assert_eq!(tail.left, tail.right);
        assert_eq!(tail.left.as_ref().map(|l| l.kind), Some(DiffLineKind::Context));
    }
}
