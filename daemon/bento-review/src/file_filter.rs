//! The filters over a review's files: all, added, modified, deleted, and the
//! ones with comments; what each lets through and how many each has. The
//! desktop, the CLI and the phone offer the same buttons, so one rule says
//! what they mean.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum FileFilter {
    #[default]
    #[serde(rename = "all")]
    All,
    #[serde(rename = "A")]
    Added,
    #[serde(rename = "M")]
    Modified,
    #[serde(rename = "D")]
    Deleted,
    #[serde(rename = "commented")]
    Commented,
}

/// A file as the filters see it: its git status, whether it has comments and
/// its path, which the search box matches.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct FilterFile {
    pub status: String,
    #[serde(default)]
    pub commented: bool,
    #[serde(default)]
    pub path: String,
}

/// How many files each filter has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct FilterCounts {
    pub all: u32,
    pub added: u32,
    pub modified: u32,
    pub deleted: u32,
    pub commented: u32,
}

/// The files a filter lets through, by index, every filter's count, and the
/// filter that acted: "with comments" is all once no file has any, as its
/// button is gone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct FilteredFiles {
    pub shown: Vec<u32>,
    pub counts: FilterCounts,
    pub filter: FileFilter,
}

/// A file's kind for the filters: added, deleted, or else modified (a
/// rename or a type change is a modification).
pub fn kind(status: &str) -> FileFilter {
    match status.trim().chars().next() {
        Some('A') => FileFilter::Added,
        Some('D') => FileFilter::Deleted,
        _ => FileFilter::Modified,
    }
}

pub fn passes(filter: FileFilter, file: &FilterFile) -> bool {
    match filter {
        FileFilter::All => true,
        FileFilter::Commented => file.commented,
        by_kind => kind(&file.status) == by_kind,
    }
}

pub fn counts(files: &[FilterFile]) -> FilterCounts {
    let of = |filter: FileFilter| files.iter().filter(|file| passes(filter, file)).count() as u32;
    FilterCounts {
        all: files.len() as u32,
        added: of(FileFilter::Added),
        modified: of(FileFilter::Modified),
        deleted: of(FileFilter::Deleted),
        commented: of(FileFilter::Commented),
    }
}

/// The filters offered, in order: "with comments" only when a file has one.
pub fn offered(counts: &FilterCounts) -> Vec<FileFilter> {
    let mut filters = vec![FileFilter::All, FileFilter::Added, FileFilter::Modified, FileFilter::Deleted];
    if counts.commented > 0 {
        filters.push(FileFilter::Commented);
    }
    filters
}

/// Whether a file's path has what was typed in the search box, ignoring case
/// and the spaces around it. Nothing typed finds every file.
pub fn found_by(search: &str, file: &FilterFile) -> bool {
    let needle = search.trim().to_lowercase();
    needle.is_empty() || file.path.to_lowercase().contains(&needle)
}

/// The files `by` and the search let through, by index into `files`. The
/// counts are over what the search finds, so they match the list shown.
pub fn filter(files: &[FilterFile], by: FileFilter, search: &str) -> FilteredFiles {
    let mut found = Vec::new();
    let mut searched = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if !found_by(search, file) {
            continue;
        }
        found.push(index as u32);
        searched.push(file.clone());
    }
    let counts = counts(&searched);
    let by = if offered(&counts).contains(&by) { by } else { FileFilter::All };
    let mut shown = Vec::new();
    for (position, file) in searched.iter().enumerate() {
        if !passes(by, file) {
            continue;
        }
        shown.push(found[position]);
    }
    FilteredFiles { shown, counts, filter: by }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(status: &str, commented: bool) -> FilterFile {
        FilterFile { status: status.into(), commented, path: String::new() }
    }

    fn at(path: &str, status: &str) -> FilterFile {
        FilterFile { status: status.into(), commented: false, path: path.into() }
    }

    #[test]
    fn the_search_narrows_the_files_and_the_counts_follow_it() {
        // Counted over what passes the search, so the numbers match the list.
        let files = [at("src/Main.rs", "M"), at("docs/readme.md", "A"), at("src/lib.rs", "A")];
        let found = filter(&files, FileFilter::Added, "  SRC/ ");
        assert_eq!(found.shown, [2], "indices into the files given");
        assert_eq!(found.counts, FilterCounts { all: 2, added: 1, modified: 1, deleted: 0, commented: 0 });
        assert_eq!(filter(&files, FileFilter::All, "").shown, [0, 1, 2], "no search, every file");
    }

    #[test]
    fn a_rename_or_a_type_change_is_a_modification() {
        assert_eq!(kind("A"), FileFilter::Added);
        assert_eq!(kind("D"), FileFilter::Deleted);
        for status in ["M", "R100", "T", "C75", ""] {
            assert_eq!(kind(status), FileFilter::Modified, "{status:?}");
        }
    }

    #[test]
    fn each_filter_lets_through_its_files_and_counts_them_all() {
        let files = [file("A", false), file("M", true), file("R100", false), file("D", true)];
        assert_eq!(filter(&files, FileFilter::All, "").shown, [0, 1, 2, 3]);
        assert_eq!(filter(&files, FileFilter::Added, "").shown, [0]);
        assert_eq!(filter(&files, FileFilter::Modified, "").shown, [1, 2]);
        assert_eq!(filter(&files, FileFilter::Deleted, "").shown, [3]);
        assert_eq!(filter(&files, FileFilter::Commented, "").shown, [1, 3]);
        assert_eq!(counts(&files), FilterCounts { all: 4, added: 1, modified: 2, deleted: 1, commented: 2 });
    }

    #[test]
    fn with_comments_is_offered_only_while_a_file_has_one() {
        let plain = [file("A", false)];
        assert_eq!(offered(&counts(&plain)), [FileFilter::All, FileFilter::Added, FileFilter::Modified, FileFilter::Deleted]);
        let filtered = filter(&plain, FileFilter::Commented, "");
        assert_eq!((filtered.filter, filtered.shown), (FileFilter::All, vec![0]), "gone, it is all");
        assert_eq!(offered(&counts(&[file("A", true)])).last(), Some(&FileFilter::Commented));
    }

    #[test]
    fn the_filters_are_named_as_the_desktop_names_them() {
        let names: Vec<String> = [FileFilter::All, FileFilter::Added, FileFilter::Modified, FileFilter::Deleted, FileFilter::Commented]
            .iter()
            .map(|filter| serde_json::to_string(filter).unwrap())
            .collect();
        assert_eq!(names, [r#""all""#, r#""A""#, r#""M""#, r#""D""#, r#""commented""#]);
    }
}
