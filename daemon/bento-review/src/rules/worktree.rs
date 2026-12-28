//! Rules into a worktree, in the form each agent reads them:
//!
//! - `.bento/RULES.md`: all of them, in order: the one copy the others point to;
//! - `CLAUDE.local.md` (Claude Code): `@.bento/RULES.md`;
//! - `opencode.json` (OpenCode): `"instructions": [".bento/RULES.md"]`;
//! - `AGENTS.override.md` (Codex): it reads it *instead of* `AGENTS.md`, so it
//!   carries the repo's `AGENTS.md` followed by the rules.
//!
//! None of them reaches git: they go in the repo's `info/exclude`, shared by
//! all its worktrees. A file of the same name that Bento did not write is left
//! alone.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Where the rules live inside a worktree.
pub const RULES_FILE: &str = ".bento/RULES.md";
/// What Codex reads by default (`project_doc_max_bytes`): past it, the rest is cut.
pub const CODEX_LIMIT: usize = 32 * 1024;
/// Marks the files Bento wrote, so it rewrites only its own.
const MARKER: &str = "<!-- bento:rules -->";
const CLAUDE_FILE: &str = "CLAUDE.local.md";
const OPENCODE_FILE: &str = "opencode.json";
const CODEX_FILE: &str = "AGENTS.override.md";
const EXCLUDED: [&str; 4] = [".bento/", CLAUDE_FILE, OPENCODE_FILE, CODEX_FILE];

/// What writing the rules into a worktree did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    /// The files written, relative to the worktree.
    pub written: Vec<String>,
    /// Files of those names that were already there and not Bento's, left alone.
    pub skipped: Vec<String>,
    /// `AGENTS.override.md` is past what Codex reads by default.
    pub codex_over_limit: bool,
}

fn is_ours(path: &Path) -> bool {
    std::fs::read_to_string(path).map(|raw| raw.contains(MARKER) || raw.contains(RULES_FILE)).unwrap_or(false)
}

/// Writes `rules` into `worktree` in every agent's form. With no rules it
/// removes what Bento wrote before, so dropping them takes effect.
pub(super) fn write_into(worktree: &Path, rules: &str) -> Result<Applied, String> {
    let mut applied = Applied::default();
    if rules.trim().is_empty() {
        remove_ours(worktree);
        return Ok(applied);
    }

    let agents_md = std::fs::read_to_string(worktree.join("AGENTS.md")).unwrap_or_default();
    let codex = match agents_md.trim() {
        "" => format!("{MARKER}\n{rules}"),
        repo_rules => format!("{MARKER}\n{repo_rules}\n\n{rules}"),
    };
    applied.codex_over_limit = codex.len() > CODEX_LIMIT;

    let opencode = serde_json::json!({ "$schema": "https://opencode.ai/config.json", "instructions": [RULES_FILE] });
    let files = [
        (RULES_FILE, format!("{MARKER}\n{rules}")),
        (CLAUDE_FILE, format!("{MARKER}\n@{RULES_FILE}\n")),
        (OPENCODE_FILE, format!("{}\n", serde_json::to_string_pretty(&opencode).map_err(|e| e.to_string())?)),
        (CODEX_FILE, codex),
    ];

    std::fs::create_dir_all(worktree.join(".bento")).map_err(|e| e.to_string())?;
    for (name, content) in files {
        let path = worktree.join(name);
        let is_foreign = path.exists() && !is_ours(&path);
        if is_foreign {
            applied.skipped.push(name.to_string());
            continue;
        }
        std::fs::write(&path, content).map_err(|e| e.to_string())?;
        applied.written.push(name.to_string());
    }
    exclude_from_git(worktree)?;
    Ok(applied)
}

fn remove_ours(worktree: &Path) {
    for name in [RULES_FILE, CLAUDE_FILE, OPENCODE_FILE, CODEX_FILE] {
        let path = worktree.join(name);
        if is_ours(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Adds Bento's files to the repo's `info/exclude`, which every worktree of
/// it shares, so they never show up as changes nor get committed.
fn exclude_from_git(worktree: &Path) -> Result<(), String> {
    let worktree_text = worktree.to_string_lossy();
    let common = crate::vcs::git_cmd(&worktree_text, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let info = Path::new(common.trim()).join("info");
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    let exclude = info.join("exclude");
    let current = std::fs::read_to_string(&exclude).unwrap_or_default();
    let missing: Vec<&str> = EXCLUDED.iter().copied().filter(|line| !current.lines().any(|have| have.trim() == *line)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut next = current;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str("# bento: rules for agents\n");
    for line in missing {
        next.push_str(line);
        next.push('\n');
    }
    std::fs::write(exclude, next).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo};

    fn git_repo(name: &str) -> crate::test_support::TestRepo {
        let main = repo(name);
        commit_file(&main.0, "x", "init");
        main
    }

    #[test]
    fn a_file_bento_did_not_write_is_left_alone() {
        let main = git_repo("rules-foreign");
        std::fs::write(main.0.join(CLAUDE_FILE), "mine\n").unwrap();

        let applied = write_into(&main.0, "rule").unwrap();

        assert_eq!(applied.skipped, vec![CLAUDE_FILE]);
        assert_eq!(std::fs::read_to_string(main.0.join(CLAUDE_FILE)).unwrap(), "mine\n");
    }

    #[test]
    fn writing_again_rewrites_and_with_no_rules_removes_what_bento_wrote() {
        let main = git_repo("rules-resync");
        write_into(&main.0, "old").unwrap();
        write_into(&main.0, "new").unwrap();
        assert!(std::fs::read_to_string(main.0.join(RULES_FILE)).unwrap().contains("new"));

        let applied = write_into(&main.0, "").unwrap();

        assert!(applied.written.is_empty());
        for name in [RULES_FILE, CLAUDE_FILE, OPENCODE_FILE, CODEX_FILE] {
            assert!(!main.0.join(name).exists(), "{name} removed");
        }
    }

    #[test]
    fn exclude_lines_are_added_once() {
        let main = git_repo("rules-exclude");
        write_into(&main.0, "rule").unwrap();
        write_into(&main.0, "rule").unwrap();

        let exclude = std::fs::read_to_string(main.0.join(".git/info/exclude")).unwrap();
        assert_eq!(exclude.matches(CLAUDE_FILE).count(), 1);
    }

    #[test]
    fn codex_over_its_default_limit_is_reported() {
        let main = git_repo("rules-limit");
        assert!(write_into(&main.0, &"x".repeat(CODEX_LIMIT + 1)).unwrap().codex_over_limit);
    }
}
