//! Which panel a worktree belongs to: a task made in Tasks, or the worktree a
//! review in Tech Review made for the branch it reviews. Each panel lists only
//! its own. The mark lives in the worktree's private folder inside the repo's
//! git folder (`.git/worktrees/<name>/`): never in the working tree, so no one
//! commits it, and it goes with the worktree when git removes it.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    #[default]
    Task,
    Review,
}

/// The file in the worktree's private git folder that holds the mark.
const MARK_FILE: &str = "bento-origin";
const REVIEW_MARK: &str = "review";

/// What a mark says: anything but a review's is a task.
pub fn parse(text: &str) -> Origin {
    match text.trim() == REVIEW_MARK {
        true => Origin::Review,
        false => Origin::Task,
    }
}

/// Marks `worktree` as made by a review. The repo's own folder is no one's
/// worktree to mark.
pub fn mark_review(worktree: &str) -> Result<(), String> {
    let Some(private) = private_git_dir(Path::new(worktree)) else {
        return Err(format!("{worktree} no es un worktree enlazado"));
    };
    std::fs::write(private.join(MARK_FILE), format!("{REVIEW_MARK}\n")).map_err(|e| e.to_string())
}

/// Which panel `worktree` belongs to.
pub fn of(worktree: &str) -> Origin {
    let Some(private) = private_git_dir(Path::new(worktree)) else { return Origin::Task };
    let text = std::fs::read_to_string(private.join(MARK_FILE)).unwrap_or_default();
    parse(&text)
}

/// A linked worktree's `.git` is a file naming its private folder
/// (`gitdir: <repo>/.git/worktrees/<name>`); the repo's own folder has a
/// directory there instead, and so has no private folder. Read from the
/// file, not asked of git: the task list reads it for every worktree.
fn private_git_dir(worktree: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(worktree.join(".git")).ok()?;
    let named = text.trim().strip_prefix("gitdir:")?.trim();
    let named = PathBuf::from(named);
    let private = match named.is_absolute() {
        true => named,
        false => worktree.join(named),
    };
    private.is_dir().then_some(private)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn linked(main: &Path, name: &str) -> PathBuf {
        let path = main.with_file_name(format!("{}-{name}", main.file_name().unwrap().to_string_lossy()));
        run(main, &["worktree", "add", "-q", "-b", name, path.to_str().unwrap()]);
        path
    }

    #[test]
    fn only_a_review_s_mark_says_review() {
        assert_eq!(parse("review\n"), Origin::Review);
        assert_eq!(parse(""), Origin::Task);
        assert_eq!(parse("whatever"), Origin::Task);
    }

    #[test]
    fn a_worktree_without_a_mark_is_a_task() {
        let main = repo("origin-task");
        commit_file(&main.0, "base\n", "base");
        let task = linked(&main.0, "task");

        assert_eq!(of(task.to_str().unwrap()), Origin::Task);
        let _ = std::fs::remove_dir_all(task);
    }

    #[test]
    fn a_marked_worktree_belongs_to_review_and_its_tree_stays_clean() {
        let main = repo("origin-review");
        commit_file(&main.0, "base\n", "base");
        let review = linked(&main.0, "review");

        mark_review(review.to_str().unwrap()).unwrap();

        assert_eq!(of(review.to_str().unwrap()), Origin::Review);
        assert_eq!(run(&review, &["status", "--porcelain"]), "");
        let _ = std::fs::remove_dir_all(review);
    }

    #[test]
    fn the_repo_s_own_folder_is_never_marked() {
        let main = repo("origin-main");
        commit_file(&main.0, "base\n", "base");

        assert!(mark_review(main.0.to_str().unwrap()).is_err());
        assert_eq!(of(main.0.to_str().unwrap()), Origin::Task);
    }
}
