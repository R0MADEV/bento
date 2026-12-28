//! What the author says about the changes before a review ("what is this, what
//! to look at"), kept per branch so the next review of it starts from there,
//! in whatever client. The desktop remembered its own; the phone and the CLI
//! sent theirs and forgot it.

use std::path::{Path, PathBuf};

const STORE: &str = "review-context";

/// What was last said about `branch` (none: the checked-out one); empty when
/// nothing was.
pub fn of_review(cwd: &str, branch: Option<&str>) -> String {
    let Some(dir) = crate::store::store_dir(STORE) else { return String::new() };
    of_review_in(&dir, cwd, branch)
}

/// The context a review runs with, kept for the next one. A client that does
/// not say (`given` is none) reviews without any and what was kept stays; one
/// that says nothing (blank) empties it.
pub fn for_run(cwd: &str, branch: Option<&str>, given: Option<String>) -> String {
    match crate::store::store_dir(STORE) {
        Some(dir) => for_run_in(&dir, cwd, branch, given),
        None => given.unwrap_or_default(),
    }
}

fn of_review_in(dir: &Path, cwd: &str, branch: Option<&str>) -> String {
    let Some(path) = path_in(dir, cwd, branch) else { return String::new() };
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Best effort: a review is not stopped because its context could not be kept.
fn for_run_in(dir: &Path, cwd: &str, branch: Option<&str>, given: Option<String>) -> String {
    let Some(given) = given else { return String::new() };
    let said = given.trim().to_string();
    let Some(path) = path_in(dir, cwd, branch) else { return said };
    if said.is_empty() {
        let _ = std::fs::remove_file(path);
        return said;
    }
    let _ = bento_core::atomic::write(&path, &said);
    said
}

/// None where there is no branch to keep it under.
fn path_in(dir: &Path, cwd: &str, branch: Option<&str>) -> Option<PathBuf> {
    let branch = crate::branches::reviewed(cwd, branch)?;
    let key = format!("{}:{branch}", crate::store::place(cwd));
    Some(crate::store::moved_in(dir, &key, &format!("{cwd}:{branch}"), "txt"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn said(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[test]
    fn the_next_review_of_a_branch_starts_from_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(for_run_in(dir.path(), "/repo", Some("feat/a"), said("  look at the «rebase»\nand the tests ")), "look at the «rebase»\nand the tests");
        assert_eq!(of_review_in(dir.path(), "/repo", Some("feat/a")), "look at the «rebase»\nand the tests");
        assert_eq!(of_review_in(dir.path(), "/repo", Some("feat/b")), "", "each branch has its own");
        assert_eq!(of_review_in(dir.path(), "/other", Some("feat/a")), "", "and each repo");
    }

    #[test]
    fn blank_empties_it_and_not_saying_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        for_run_in(dir.path(), "/repo", Some("feat/a"), said("x"));
        assert_eq!(for_run_in(dir.path(), "/repo", Some("feat/a"), None), "", "not used without being asked");
        assert_eq!(of_review_in(dir.path(), "/repo", Some("feat/a")), "x");
        for_run_in(dir.path(), "/repo", Some("feat/a"), said("  "));
        assert_eq!(of_review_in(dir.path(), "/repo", Some("feat/a")), "");
    }

    #[test]
    fn the_working_tree_s_is_its_branch_s() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo("context");
        commit_file(&repo.0, "root\n", "root");
        run(&repo.0, &["checkout", "-qb", "feat/a"]);
        let cwd = repo.0.to_str().unwrap();
        for_run_in(dir.path(), cwd, None, said("x"));
        assert_eq!(of_review_in(dir.path(), cwd, Some("feat/a")), "x");
    }
}
