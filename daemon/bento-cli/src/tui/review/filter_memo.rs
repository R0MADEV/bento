//! The file filter's answer, kept while what it reads stays the same. It ran
//! several times per frame, each building a copy of every file's path and
//! status.

use std::hash::{Hash, Hasher};

use bento_review::file_filter::FilteredFiles;
use serde_json::Value;

/// The last answer and what it was worked out from.
#[derive(Default)]
pub(super) struct FilterMemo {
    kept: Option<(u64, FilteredFiles)>,
    /// How many times it was worked out, for the tests.
    pub(super) builds: usize,
}

impl FilterMemo {
    /// The answer for `mark`, worked out by `build` only when it changed.
    pub(super) fn get(&mut self, mark: u64, build: impl FnOnce() -> FilteredFiles) -> FilteredFiles {
        if let Some((kept_for, filtered)) = &self.kept {
            if *kept_for == mark {
                return filtered.clone();
            }
        }
        self.builds += 1;
        let filtered = build();
        self.kept = Some((mark, filtered.clone()));
        filtered
    }
}

/// What the filter reads, as one number: each file's path and status, the
/// paths with comments, the filter and the search.
pub(super) fn mark(files: &[Value], comments: &[Value], filter: &str, search: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let field = |value: &Value, key: &str, hasher: &mut std::collections::hash_map::DefaultHasher| {
        value.get(key).and_then(Value::as_str).unwrap_or_default().hash(hasher);
    };
    files.len().hash(&mut hasher);
    for file in files {
        field(file, "path", &mut hasher);
        field(file, "status", &mut hasher);
    }
    comments.len().hash(&mut hasher);
    for comment in comments {
        field(comment, "path", &mut hasher);
    }
    filter.hash(&mut hasher);
    search.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn it_is_worked_out_again_only_when_what_it_reads_changed() {
        let mut memo = FilterMemo::default();
        let files = vec![json!({ "path": "a.rs", "status": "M" })];
        let first = mark(&files, &[], "All", "");
        memo.get(first, FilteredFiles::default);
        memo.get(first, FilteredFiles::default);
        assert_eq!(memo.builds, 1);
        memo.get(mark(&files, &[], "All", "a"), FilteredFiles::default);
        assert_eq!(memo.builds, 2);
    }

    #[test]
    fn everything_the_filter_reads_is_in_the_mark() {
        let files = vec![json!({ "path": "a.rs", "status": "M" })];
        let base = mark(&files, &[], "All", "");
        let added = vec![json!({ "path": "a.rs", "status": "A" })];
        assert_ne!(mark(&added, &[], "All", ""), base, "the status");
        assert_ne!(mark(&files, &[json!({ "path": "a.rs" })], "All", ""), base, "a comment");
        assert_ne!(mark(&files, &[], "Added", ""), base, "the filter");
        assert_ne!(mark(&files, &[], "All", "b"), base, "the search");
    }
}
