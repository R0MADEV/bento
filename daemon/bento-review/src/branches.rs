//! The repository's branches: which is the main one, which exist on the remotes and
//! which can be reviewed. No UI: used by the panel, the daemon and the CLI.

use crate::vcs::{git_cmd, is_safe_branch};

/// Whether the directory is a git repository. Cheap and side-effect free: it's the
/// first check of almost everything else.
pub fn is_git_repo(cwd: &str) -> bool {
    git_cmd(cwd, &["rev-parse", "--git-dir"]).is_ok()
}

/// Whether a folder is a repo's top, by its `.git` (a folder, or a file in a
/// worktree), without starting git: for lists that mark every folder they
/// show, where a process per row is not worth a dot.
pub fn has_git_folder(path: &std::path::Path) -> bool {
    path.join(".git").exists()
}

/// The top folder of the repo `path` is in; None outside one.
pub fn repo_root(path: &str) -> Option<String> {
    let is_folder = std::path::Path::new(path).is_dir();
    if !is_folder {
        return None;
    }
    let top = git_cmd(path, &["rev-parse", "--show-toplevel"]).ok()?;
    Some(top.trim().to_string()).filter(|top| !top.is_empty())
}

/// The repository's main branch. `origin/HEAD` first; if there isn't one
/// (clones without a remote, remotes without HEAD), `main` is tried, falling
/// back to `master`.
pub fn default_branch(cwd: &str) -> String {
    if let Ok(out) = git_cmd(cwd, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]) {
        let branch = out.trim().trim_start_matches("origin/").to_string();
        if !branch.is_empty() {
            return branch;
        }
    }
    if git_cmd(cwd, &["rev-parse", "--verify", "main"]).is_ok() {
        return "main".into();
    }
    "master".into()
}

/// `origin`'s branches, without the prefix. It's the list for "where does this
/// task come from?", where the remote is taken for granted.
pub fn remote_branches(cwd: &str) -> Result<Vec<String>, String> {
    let raw = for_each_ref(cwd, "refs/remotes/origin")?;
    let mut branches = Vec::new();
    for line in raw.lines() {
        let Some(branch) = line.strip_prefix("origin/") else { continue };
        let is_usable = branch != "HEAD" && is_safe_branch(branch);
        if !is_usable {
            continue;
        }
        branches.push(branch.to_string());
    }
    Ok(branches)
}

/// The branches of every remote, qualified (`daimoxd/feat/foo`), because
/// with several remotes the bare name is ambiguous.
pub fn all_remote_branches(cwd: &str) -> Result<Vec<String>, String> {
    let raw = for_each_ref(cwd, "refs/remotes")?;
    let mut branches = Vec::new();
    for line in raw.lines() {
        let is_usable = !line.ends_with("/HEAD") && is_safe_branch(line);
        if !is_usable {
            continue;
        }
        branches.push(line.to_string());
    }
    Ok(branches)
}

/// The git branch to compare against to see a PR. The PR's branch belongs to
/// whoever opened it and usually doesn't exist in your copy: what does is its
/// remote. Asking for the diff against the bare name returns no files,
/// and a PR with sixty-six shows up empty.
pub fn branch_for(branches: &[String], head_ref: &str) -> String {
    let remote = format!("origin/{head_ref}");
    branches
        .iter()
        .find(|b| *b == head_ref || b.ends_with(&format!("/{head_ref}")))
        .cloned()
        .unwrap_or(remote)
}

/// Whether two names are the same branch, one maybe through its remote
/// (`origin/feat/x` and `feat/x`): what a PR names and what a client lists.
pub fn same_branch(one: &str, other: &str) -> bool {
    // A remote is one segment: `origin/`, never `team/feat/`.
    let through_remote = |long: &str, short: &str| long.strip_suffix(short).and_then(|rest| rest.strip_suffix('/')).is_some_and(|remote| !remote.is_empty() && !remote.contains('/'));
    one == other || through_remote(one, other) || through_remote(other, one)
}

/// The branch a review is of, what its report and its viewed marks are kept
/// under: the one named, or with none the one checked out (the working
/// tree). None where there is no branch to say.
pub fn reviewed(cwd: &str, branch: Option<&str>) -> Option<String> {
    let named = branch.map(str::trim).filter(|branch| !branch.is_empty()).map(str::to_string);
    named.or_else(|| crate::vcs::current_branch(cwd).ok()).filter(|branch| !branch.is_empty())
}

/// What a review compares against unless told otherwise: the main branch
/// on origin when there is one, else the main branch itself. Every client
/// starts from it; one had "main" written in, and in a repo whose main
/// branch is another it showed no file at all.
pub fn review_base(cwd: &str) -> String {
    let branch = default_branch(cwd);
    let remote = format!("origin/{branch}");
    // One check of that ref: listing every branch to look for it took four.
    let has_remote = is_safe_branch(&branch) && git_cmd(cwd, &["rev-parse", "--verify", "-q", &format!("refs/remotes/{remote}")]).is_ok();
    if has_remote { remote } else { branch }
}

/// The base asked for, else `review_base`: what every endpoint compares
/// against, never a branch name written in by a client or a handler.
pub fn base_or_review_base(asked: Option<&str>, cwd: &str) -> String {
    let asked = asked.filter(|base| !base.is_empty());
    match asked {
        Some(base) => base.to_string(),
        None => review_base(cwd),
    }
}

/// The branches that can be reviewed: local ones first (the tasks), then
/// the qualified remote ones like `origin/main`.
pub fn review_branches(cwd: &str) -> Result<Vec<String>, String> {
    if !is_git_repo(cwd) {
        return Err("not a git repository".into());
    }
    // Both kinds in one call; the full name says which kind each one is.
    let raw = git_cmd(cwd, &["for-each-ref", "--format=%(refname)%09%(refname:short)", "refs/heads", "refs/remotes"])?;
    let mut local = String::new();
    let mut remote = String::new();
    for line in raw.lines() {
        let Some((full, short)) = line.split_once('\t') else { continue };
        let target = if full.starts_with("refs/heads/") { &mut local } else { &mut remote };
        target.push_str(short);
        target.push('\n');
    }
    Ok(parse_review_branches(&local, &remote))
}

fn for_each_ref(cwd: &str, refs: &str) -> Result<String, String> {
    if !is_git_repo(cwd) {
        return Err("not a git repository".into());
    }
    git_cmd(cwd, &["for-each-ref", "--format=%(refname:short)", refs])
}

fn parse_review_branches(local: &str, remote: &str) -> Vec<String> {
    let mut branches = Vec::new();
    for branch in local.lines().chain(remote.lines()) {
        let branch = branch.trim();
        let unusable = branch.is_empty()
            || branch == "HEAD"
            || branch.ends_with("/HEAD")
            || !is_safe_branch(branch);
        if unusable {
            continue;
        }
        let is_listed = branches.iter().any(|existing| existing == branch);
        if is_listed {
            continue;
        }
        branches.push(branch.to_string());
    }
    branches
}

#[cfg(test)]
mod one_call_tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};
    use std::path::Path;

    /// What two `for-each-ref` (and two repo checks) answered before.
    fn the_old_branches(cwd: &str) -> Vec<String> {
        let local = git_cmd(cwd, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]).unwrap();
        let remote = git_cmd(cwd, &["for-each-ref", "--format=%(refname:short)", "refs/remotes"]).unwrap();
        parse_review_branches(&local, &remote)
    }

    fn clone_with_branches(name: &str) -> (crate::test_support::TestRepo, crate::test_support::TestRepo) {
        let origin = repo(&format!("{name}-origin"));
        commit_file(&origin.0, "base\n", "base");
        run(&origin.0, &["branch", "feat/remote-only"]);
        let clone = repo(&format!("{name}-clone"));
        std::fs::remove_dir_all(&clone.0).unwrap();
        run(Path::new("/"), &["clone", "-q", origin.0.to_str().unwrap(), clone.0.to_str().unwrap()]);
        run(&clone.0, &["branch", "task/local"]);
        (origin, clone)
    }

    /// The branches and the base cost four and five git calls; one each now,
    /// with the same answer.
    #[test]
    fn the_branches_read_in_one_call_are_the_same() {
        let (_origin, clone) = clone_with_branches("branches-one");
        let cwd = clone.0.to_str().unwrap();
        assert_eq!(review_branches(cwd).unwrap(), the_old_branches(cwd));
        assert!(review_branches(cwd).unwrap().contains(&"origin/feat/remote-only".to_string()));
    }

    #[test]
    fn the_base_is_origin_s_main_branch_when_origin_has_it_and_the_branch_otherwise() {
        let (_origin, clone) = clone_with_branches("base-one");
        let cwd = clone.0.to_str().unwrap();
        let branch = default_branch(cwd);
        assert_eq!(review_base(cwd), format!("origin/{branch}"));

        let alone = repo("base-alone");
        commit_file(&alone.0, "base\n", "base");
        let alone_cwd = alone.0.to_str().unwrap();
        assert_eq!(review_base(alone_cwd), default_branch(alone_cwd));
    }

    #[test]
    fn a_folder_that_is_not_a_repo_has_no_branches() {
        assert!(review_branches("/no/such/repo").is_err());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_review_is_of_the_branch_named_or_else_of_none_outside_a_repo() {
        use super::reviewed;
        assert_eq!(reviewed("/no/es/un/repo", Some("feat/x")).as_deref(), Some("feat/x"));
        assert_eq!(reviewed("/no/es/un/repo", Some("  ")), None, "a blank one is none");
        assert_eq!(reviewed("/no/es/un/repo", None), None);
    }

    #[test]
    fn a_branch_is_the_same_through_its_remote_and_not_by_a_suffix() {
        use super::same_branch;
        assert!(same_branch("feat/x", "feat/x"));
        assert!(same_branch("origin/feat/x", "feat/x"));
        assert!(same_branch("feat/x", "origin/feat/x"));
        assert!(!same_branch("team/feat/x", "x"), "a remote is one segment");
        assert!(!same_branch("feat/xy", "y"), "a suffix is not a branch");
        assert!(!same_branch("feat/x", "feat/y"));
    }

    #[test]
    fn a_folder_inside_a_repo_has_the_repo_s_top_as_its_root() {
        let repo = crate::test_support::repo("root");
        let inner = repo.0.join("src").join("deep");
        std::fs::create_dir_all(&inner).unwrap();
        let top = std::fs::canonicalize(&repo.0).unwrap().to_string_lossy().to_string();
        assert_eq!(super::repo_root(&inner.to_string_lossy()), Some(top.clone()));
        assert_eq!(super::repo_root(&top), Some(top));
        assert_eq!(super::repo_root("/"), None, "not a repo");
        assert_eq!(super::repo_root("/no/such/folder"), None);
    }

    #[test]
    fn a_prs_branch_resolves_to_the_remote_one_that_git_has() {
        // A PR's branch belongs to whoever opened it: it doesn't exist in your copy,
        // only its remote does. Asking for the diff against the bare name returns
        // no files, which is how a PR looks empty without being so.
        let branches = vec![
            "main".to_string(),
            "origin/main".to_string(),
            "origin/DEITU-1450-rebranding-dashboard".to_string(),
        ];

        assert_eq!(
            super::branch_for(&branches, "DEITU-1450-rebranding-dashboard"),
            "origin/DEITU-1450-rebranding-dashboard",
        );
    }

    #[test]
    fn a_branch_you_do_have_locally_is_used_as_is() {
        let branches = vec!["mi-rama".to_string(), "origin/mi-rama".to_string()];

        assert_eq!(super::branch_for(&branches, "mi-rama"), "mi-rama", "la local va primero");
    }

    #[test]
    fn without_the_branch_listed_it_falls_back_to_origin() {
        // Right after the PR is opened, an old fetch may not have it yet.
        assert_eq!(super::branch_for(&[], "nueva"), "origin/nueva");
    }

    #[test]
    fn a_branch_ending_the_same_is_not_the_same_branch() {
        // "origin/otra-mi-rama" ends in "mi-rama" but isn't that branch.
        let branches = vec!["origin/otra-mi-rama".to_string()];

        assert_eq!(super::branch_for(&branches, "mi-rama"), "origin/mi-rama");
    }
    use super::*;

    #[test]
    fn a_review_starts_from_the_main_branch_on_origin_when_there_is_one() {
        use crate::test_support::{commit_file, repo, run};
        let repo = repo("review-base");
        commit_file(&repo.0, "uno", "uno");
        let cwd = repo.0.to_string_lossy().to_string();
        let main = super::default_branch(&cwd);
        assert_eq!(super::review_base(&cwd), main, "no origin: the main branch itself");
        run(&repo.0, &["update-ref", &format!("refs/remotes/origin/{main}"), "HEAD"]);
        assert_eq!(super::review_base(&cwd), format!("origin/{main}"));
    }

    #[test]
    fn review_branches_include_local_tasks_and_qualified_remotes() {
        let branches = parse_review_branches(
            "main\nfeat/NIXON-501\n",
            "origin/HEAD\norigin/main\nupstream/release\n",
        );
        assert_eq!(branches, vec![
            "main",
            "feat/NIXON-501",
            "origin/main",
            "upstream/release",
        ]);
    }

    #[test]
    fn review_branches_drop_duplicates_and_unsafe_names() {
        let branches = parse_review_branches("main\nmain\n--force\n", "origin/main\n");
        assert_eq!(branches, vec!["main", "origin/main"]);
    }
}
