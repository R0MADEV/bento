//! The folder view of a review's files: each folder once, in name order, as
//! a heading followed by its files in the order they came. The desktop, the
//! CLI and the phone draw the same tree, so one rule says how it is built.

use serde::Serialize;

/// One row of the tree: a folder heading, or a file by its index in the list
/// that was grouped. Files at the root have no heading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TreeEntry {
    Dir { name: String },
    File { index: u32 },
}

/// The folder a path lives in; empty for a file at the root.
fn folder(path: &str) -> &str {
    path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

/// The tree rows for `paths`, grouped by folder.
pub fn tree<S: AsRef<str>>(paths: &[S]) -> Vec<TreeEntry> {
    let mut dirs: Vec<(&str, Vec<u32>)> = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let dir = folder(path.as_ref());
        let index = index as u32;
        match dirs.iter_mut().find(|(name, _)| *name == dir) {
            Some((_, files)) => files.push(index),
            None => dirs.push((dir, vec![index])),
        }
    }
    dirs.sort_by(|(a, _), (b, _)| a.cmp(b));
    dirs.into_iter()
        .flat_map(|(dir, files)| {
            let head = (!dir.is_empty()).then(|| TreeEntry::Dir { name: dir.to_string() });
            head.into_iter().chain(files.into_iter().map(|index| TreeEntry::File { index }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> TreeEntry {
        TreeEntry::Dir { name: name.into() }
    }

    fn file(index: u32) -> TreeEntry {
        TreeEntry::File { index }
    }

    #[test]
    fn root_files_come_first_without_a_heading() {
        assert_eq!(tree(&["src/a.rs", "README.md"]), vec![file(1), dir("src"), file(0)]);
    }

    #[test]
    fn each_folder_appears_once_in_name_order_keeping_its_files_order() {
        let paths = ["b/x.rs", "a/z.rs", "b/y.rs", "a/w.rs"];
        assert_eq!(tree(&paths), vec![dir("a"), file(1), file(3), dir("b"), file(0), file(2)]);
    }

    #[test]
    fn nested_folders_are_headed_by_their_full_path() {
        assert_eq!(tree(&["src/tui/a.rs"]), vec![dir("src/tui"), file(0)]);
    }

    #[test]
    fn it_serializes_tagged_by_kind() {
        let json = serde_json::to_value(tree(&["d/f"])).expect("json");
        assert_eq!(json, serde_json::json!([{ "kind": "dir", "name": "d" }, { "kind": "file", "index": 0 }]));
    }
}
