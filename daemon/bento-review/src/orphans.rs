//! Review checkouts left behind by a daemon that died mid-review. Each is
//! named after the process that made it (`worktree::unique_suffix`); one
//! whose maker is gone will never be released by it, so the next daemon
//! removes it on its way up.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::worktree::{is_managed_review_worktree, release_managed_context_path};

const PREFIX: &str = "bento-review-context-";

/// The process that made a review checkout, from its name:
/// `bento-review-context-{hash}-{nanos}-{pid}-{count}`.
fn maker_of(name: &str) -> Option<u32> {
    let rest = name.strip_prefix(PREFIX)?;
    let mut parts = rest.rsplit('-');
    let _count = parts.next()?;
    parts.next()?.parse().ok()
}

/// The names among `names` whose maker is not in `alive`. A name that does
/// not say its maker is left alone: it may be anyone's.
fn orphaned(names: &[String], alive: &HashSet<u32>) -> Vec<String> {
    let mut orphans = Vec::new();
    for name in names {
        let Some(maker) = maker_of(name) else { continue };
        if alive.contains(&maker) {
            continue;
        }
        orphans.push(name.clone());
    }
    orphans
}

/// Removes the review checkouts no living process will release, and says
/// how many it removed.
pub fn release_orphans(alive: &HashSet<u32>) -> usize {
    let dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(PREFIX) {
            names.push(name);
        }
    }
    let mut released = 0;
    for name in orphaned(&names, alive) {
        let path: PathBuf = dir.join(&name);
        if !is_managed_review_worktree(&path) {
            continue;
        }
        if release_managed_context_path(&path).is_ok() {
            released += 1;
        }
    }
    released
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkout_says_which_process_made_it() {
        assert_eq!(maker_of("bento-review-context-aaa784b2834e6eaa-18f5452f8514af70-40243-0"), Some(40243));
        assert_eq!(maker_of("bento-review-context-raro"), None);
        assert_eq!(maker_of("otra-cosa-1-2"), None);
    }

    #[test]
    fn only_those_whose_maker_is_gone_are_orphans() {
        let names = vec![
            "bento-review-context-a-1-100-0".to_string(),
            "bento-review-context-b-2-200-3".to_string(),
            "bento-review-context-sin-dueño".to_string(),
        ];
        let alive = HashSet::from([200]);
        assert_eq!(orphaned(&names, &alive), vec!["bento-review-context-a-1-100-0".to_string()]);
    }
}
