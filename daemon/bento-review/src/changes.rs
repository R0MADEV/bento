//! A worktree's uncommitted changes, file by file: each file's slice of the
//! patch, its state in the index and its added / removed line counts. The
//! desktop's Tasks view lists them this way (`tasksDiffView.ts`,
//! `fileState.ts`); here so every client lists them the same.

use serde::{Deserialize, Serialize};

use crate::diff_lines::{diff_lines, DiffLineKind};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct WorktreeChange {
    /// As the patch names it (`a/<path>`).
    pub path: String,
    /// `untracked`, `staged + modified`, `staged`, `unstaged`, or empty when
    /// `git status` does not mention it.
    pub state: String,
    pub added: u32,
    pub removed: u32,
    /// This file's part of the patch, from its `diff --git` line.
    pub patch: String,
}

/// The state of each path in `git status --porcelain`. A rename is filed
/// under its new path; a quoted path loses its quotes.
pub fn file_states(porcelain: &str) -> Vec<(String, String)> {
    let mut states = Vec::new();
    for line in porcelain.lines() {
        if line.is_empty() {
            continue;
        }
        let mut codes = line.chars();
        let (x, y) = (codes.next().unwrap_or(' '), codes.next().unwrap_or(' '));
        let named = line.get(3..).unwrap_or_default().trim();
        let path = named.rsplit_once(" -> ").map_or(named, |(_, new)| new);
        let state = match (x, y) {
            ('?', '?') => "untracked",
            (' ', _) => "unstaged",
            (_, ' ') => "staged",
            _ => "staged + modified",
        };
        states.push((path.trim_matches('"').to_string(), state.to_string()));
    }
    states
}

/// The patch cut into its files, in order, each with its state and counts.
pub fn changed_files(patch: &str, porcelain: &str) -> Vec<WorktreeChange> {
    let states = file_states(porcelain);
    let mut starts: Vec<usize> = Vec::new();
    for (at, _) in patch.match_indices("diff --git ") {
        let starts_a_line = at == 0 || patch[..at].ends_with('\n');
        if !starts_a_line {
            continue;
        }
        starts.push(at);
    }
    starts.push(patch.len());
    let mut changes = Vec::new();
    for bounds in starts.windows(2) {
        let chunk = &patch[bounds[0]..bounds[1]];
        let path = chunk_path(chunk);
        let state = states.iter().find(|(named, _)| *named == path).map(|(_, state)| state.clone()).unwrap_or_default();
        let lines = diff_lines(chunk);
        let count = |kind: DiffLineKind| lines.iter().filter(|line| line.kind == kind).count() as u32;
        changes.push(WorktreeChange { added: count(DiffLineKind::Added), removed: count(DiffLineKind::Removed), path, state, patch: chunk.to_string() });
    }
    changes
}

/// A file of a patch as a review lists it: its path, its part of the patch,
/// its counts, and whether it was added (`A`), deleted (`D`) or else
/// modified (`M`), as its header says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct PatchFile {
    pub file: String,
    pub chunk: String,
    pub additions: u32,
    pub deletions: u32,
    pub state: String,
}

/// The patch cut into its files, as the review and the diff panels list them.
pub fn patch_files(patch: &str) -> Vec<PatchFile> {
    changed_files(patch, "")
        .into_iter()
        .map(|change| PatchFile { state: header_state(&change.patch).to_string(), file: change.path, additions: change.added, deletions: change.removed, chunk: change.patch })
        .collect()
}

fn header_state(chunk: &str) -> &'static str {
    let header = chunk.lines().take_while(|line| !line.starts_with("@@"));
    let mut state = "M";
    for line in header {
        if line.starts_with("new file mode") {
            state = "A";
        }
        if line.starts_with("deleted file mode") {
            state = "D";
        }
    }
    state
}

/// `diff --git a/<path> b/<path>` → `<path>`, the old side, as the app names it.
fn chunk_path(chunk: &str) -> String {
    let first = chunk.lines().next().unwrap_or_default();
    let paths = first.strip_prefix("diff --git a/").unwrap_or(first);
    paths.rsplit_once(" b/").map_or(paths, |(old, _)| old).to_string()
}

/// The changed files of the task at `cwd`, read from it: its patch and its
/// `git status`, cut per file by `changed_files`. Every client lists a task's
/// changes from this one read instead of putting the two together itself.
pub fn of_worktree(cwd: &str) -> Result<Vec<WorktreeChange>, String> {
    // Independent: asked side by side.
    let (status, patch) = std::thread::scope(|scope| {
        let patch = scope.spawn(|| crate::status::worktree_diff(cwd));
        let status = crate::status::status(cwd);
        (status, patch.join().unwrap_or_else(|_| Err("diff failed".into())))
    });
    Ok(changed_files(&patch?, &status?.raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_s_files_carry_their_state_counts_and_chunk() {
        let patch = "diff --git a/nuevo.rs b/nuevo.rs\nnew file mode 100644\n--- /dev/null\n+++ b/nuevo.rs\n@@ -0,0 +1 @@\n+uno\ndiff --git a/viejo.rs b/viejo.rs\ndeleted file mode 100644\n--- a/viejo.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-dos\ndiff --git a/sql.rs b/sql.rs\n--- a/sql.rs\n+++ b/sql.rs\n@@ -1 +1 @@\n--- comentario\n+-- nuevo\n";
        let files = patch_files(patch);
        let read: Vec<(&str, &str, u32, u32)> = files.iter().map(|f| (f.file.as_str(), f.state.as_str(), f.additions, f.deletions)).collect();
        assert_eq!(read, [("nuevo.rs", "A", 1, 0), ("viejo.rs", "D", 0, 1), ("sql.rs", "M", 1, 1)], "a removed `-- comment` line counts");
        assert!(files[0].chunk.starts_with("diff --git a/nuevo.rs"));
        assert!(patch_files("").is_empty());
    }

    const PATCH: &str = "\
diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -1,2 +1,3 @@
 keep
-old
+new
+more
diff --git a/q.sql b/q.sql
--- a/q.sql
+++ b/q.sql
@@ -1 +1 @@
--- comment
+select 1
";

    #[test]
    fn each_porcelain_line_gets_its_state() {
        let states = file_states(" M src/a.ts\nM  staged.ts\nMM both.ts\n?? new.ts\nR  old.ts -> renamed.ts\n M \"with space.ts\"\n");
        assert_eq!(states, [
            ("src/a.ts".to_string(), "unstaged".to_string()),
            ("staged.ts".into(), "staged".into()),
            ("both.ts".into(), "staged + modified".into()),
            ("new.ts".into(), "untracked".into()),
            ("renamed.ts".into(), "staged".into()),
            ("with space.ts".into(), "unstaged".into()),
        ]);
    }

    #[test]
    fn the_patch_is_cut_per_file_with_counts_and_state() {
        let files = changed_files(PATCH, " M src/a.ts\nM  q.sql\n");
        let read: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.state.as_str(), f.added, f.removed)).collect();
        assert_eq!(read, [("src/a.ts", "unstaged", 2, 1), ("q.sql", "staged", 1, 1)]);
        assert!(files[0].patch.starts_with("diff --git a/src/a.ts"));
        assert!(files[0].patch.ends_with("+more\n"));
        assert!(files[1].patch.starts_with("diff --git a/q.sql"));
    }

    /// `-- comment` removed reads `--- comment`: still a removed line.
    #[test]
    fn a_removed_line_that_starts_with_dashes_counts() {
        let files = changed_files(PATCH, "");
        assert_eq!((files[1].added, files[1].removed), (1, 1));
        assert_eq!(files[1].state, "");
    }

    #[test]
    fn a_task_s_changes_are_read_from_it() {
        use crate::test_support::{commit_file, repo};
        let repo = repo("changes-of-worktree");
        commit_file(&repo.0, "uno\n", "first");
        std::fs::write(repo.0.join("file.txt"), "uno\ndos\n").unwrap();
        std::fs::write(repo.0.join("nuevo.txt"), "hola\n").unwrap();

        let changes = of_worktree(repo.0.to_str().unwrap()).unwrap();

        let mut read = Vec::new();
        for change in &changes {
            read.push((change.path.as_str(), change.added));
        }
        read.sort();
        assert_eq!(read, [("file.txt", 1), ("nuevo.txt", 1)]);
    }

    #[test]
    fn no_changes_is_no_files() {
        assert!(changed_files("", "").is_empty());
        assert!(changed_files("  \n", "").is_empty());
    }
}
