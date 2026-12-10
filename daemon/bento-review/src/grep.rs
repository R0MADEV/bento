//! Looking for a word across a task's files: where a variable is defined or
//! used, in the files it changed and in those it did not. `git grep`, so what
//! git ignores is skipped, plus the task's new, still untracked files.

use crate::vcs::git_cmd_exit1_ok;

/// A line that has what was looked for.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    /// From the task's top folder.
    pub path: String,
    pub line: u32,
    pub text: String,
}

/// Enough to read through; a word in every file says to look for a longer one.
pub const MOST: usize = 500;

/// The lines of the task at `cwd` that have `query`, taken as it is written:
/// no pattern. Lowercase looks in any case, as an editor's smart case does.
pub fn grep(cwd: &str, query: &str) -> Result<Vec<Found>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let is_any_case = !query.chars().any(char::is_uppercase);
    let mut args = vec!["grep", "-z", "-n", "-I", "--untracked", "--fixed-strings", "--no-color"];
    if is_any_case {
        args.push("-i");
    }
    args.extend(["-e", query, "--"]);
    // Exit 1 is "nothing found", not a failure.
    let out = git_cmd_exit1_ok(cwd, &args)?;
    let mut hits = Vec::new();
    for line in out.lines() {
        if hits.len() == MOST {
            break;
        }
        let Some(hit) = found(line) else { continue };
        hits.push(hit);
    }
    Ok(hits)
}

/// One line of `git grep -z -n`: path, number and text apart by NULs.
fn found(line: &str) -> Option<Found> {
    let mut parts = line.splitn(3, '\0');
    let path = parts.next()?.to_string();
    let line = parts.next()?.parse().ok()?;
    let text = parts.next()?.to_string();
    Some(Found { path, line, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    fn repo() -> test_support::TestRepo {
        let repo = test_support::repo("grep");
        std::fs::create_dir_all(repo.0.join("src")).unwrap();
        std::fs::write(repo.0.join("src/scroll.ts"), "const timelineRef = useRef(null);\nconst other = 1;\n").unwrap();
        std::fs::write(repo.0.join("src/view.ts"), "import { timelineRef } from './scroll';\nTimelineRef.current = x;\n").unwrap();
        std::fs::write(repo.0.join(".gitignore"), "dist/\n").unwrap();
        std::fs::create_dir_all(repo.0.join("dist")).unwrap();
        std::fs::write(repo.0.join("dist/bundle.js"), "timelineRef\n").unwrap();
        test_support::run(&repo.0, &["add", "src/scroll.ts", ".gitignore"]);
        test_support::run(&repo.0, &["commit", "-qm", "first"]);
        repo
    }

    fn places(found: &[Found]) -> Vec<(String, u32)> {
        found.iter().map(|found| (found.path.clone(), found.line)).collect()
    }

    #[test]
    fn it_finds_the_word_in_tracked_and_new_files_but_not_ignored_ones() {
        let repo = repo();
        let found = grep(&repo.0.to_string_lossy(), "timelineRef").unwrap();
        assert_eq!(places(&found), vec![("src/scroll.ts".into(), 1), ("src/view.ts".into(), 1)], "{found:?}");
        assert_eq!(found[0].text, "const timelineRef = useRef(null);");
    }

    #[test]
    fn lowercase_looks_in_any_case() {
        let repo = repo();
        let found = grep(&repo.0.to_string_lossy(), "timelineref").unwrap();
        assert_eq!(found.len(), 3, "{found:?}");
    }

    #[test]
    fn what_is_typed_is_not_a_pattern() {
        let repo = repo();
        assert_eq!(grep(&repo.0.to_string_lossy(), "useRef(").unwrap().len(), 1);
    }

    #[test]
    fn nothing_found_is_no_error() {
        let repo = repo();
        assert_eq!(grep(&repo.0.to_string_lossy(), "nowhere-to-be-seen").unwrap(), vec![]);
        assert_eq!(grep(&repo.0.to_string_lossy(), "  ").unwrap(), vec![], "blank looks for nothing");
    }
}
