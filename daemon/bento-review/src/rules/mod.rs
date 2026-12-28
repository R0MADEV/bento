//! The rules Bento hands every agent working in a task or a review: markdown
//! files kept in Bento's store, written into each worktree when it is made in
//! the form each agent reads them (`worktree`).
//!
//! Two scopes:
//! - **global** (`~/.bento/rules/global/<name>.md`): the user's own rules,
//!   given to every project's tasks and reviews, always and first;
//! - **project** (`~/.bento/rules/projects/<key>/<name>.md`): a project's own,
//!   seen only by it, each chosen for its tasks, its reviews or both, in order
//!   (`~/.bento/rules/projects/<key>.json`). Every project is different, so
//!   no project's rules reach another.

mod overview;
mod worktree;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use overview::{apply_open_tasks, choose, overview, tree, Choice, Overview, ProjectRules, Tree};
pub use worktree::{Applied, CODEX_LIMIT, RULES_FILE};

/// Which worktree the rules are for: a task's, or a review's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Review,
}

/// A project's rules chosen for its tasks and its reviews, by name and in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSets {
    #[serde(default)]
    pub task: Vec<String>,
    #[serde(default)]
    pub review: Vec<String>,
}

impl RuleSets {
    pub fn of(&self, kind: Kind) -> &[String] {
        match kind {
            Kind::Task => &self.task,
            Kind::Review => &self.review,
        }
    }
}

fn store_root() -> Result<PathBuf, String> {
    crate::store::store_dir("rules").ok_or_else(|| "no home dir".to_string())
}

/// Where a project's rules are filed: by its git remote, so every clone of it
/// — wherever each developer keeps it, a task's worktree included, cloned again
/// somewhere else — finds the same rules. A repo with no remote, by its folder.
fn project_key(folder: &str) -> String {
    crate::store::fnv1a(&identity(folder))
}

/// What makes a project the same one anywhere: its `origin` (else its first
/// remote) as `host/owner/repo`, or its own folder when it has none.
fn identity(folder: &str) -> String {
    let remote = crate::vcs::git_cmd(folder, &["remote", "get-url", "origin"]).ok().or_else(|| {
        let first = crate::vcs::git_cmd(folder, &["remote"]).ok()?.lines().next()?.trim().to_string();
        crate::vcs::git_cmd(folder, &["remote", "get-url", &first]).ok()
    });
    match remote.map(|url| normalize_remote(&url)).filter(|url| !url.is_empty()) {
        Some(url) => url,
        None => project_of(folder),
    }
}

/// `git@github.com:Irontec/isbc.git`, `https://user@github.com/irontec/isbc`
/// and `ssh://git@github.com:22/irontec/isbc.git` are all `github.com/irontec/isbc`.
fn normalize_remote(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
        None => url.split_once(':').unwrap_or((url, "")),
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let path = path.trim_matches('/');
    if path.is_empty() {
        return host.to_lowercase();
    }
    format!("{host}/{path}").to_lowercase()
}

/// The folder of a scope's rules: `None` is the global one.
fn folder_of(root: &Path, project: Option<&str>) -> PathBuf {
    match project {
        None => root.join("global"),
        Some(folder) => root.join("projects").join(project_key(folder)),
    }
}

/// Which project a folder of rules is: written beside them, since the folder
/// is named by a hash. `None` for global.
const PATH_FILE: &str = "PATH";

fn remember_project(root: &Path, project: Option<&str>) -> Result<(), String> {
    let Some(folder) = project else { return Ok(()) };
    let dir = folder_of(root, Some(folder));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(PATH_FILE), project_of(folder)).map_err(|e| e.to_string())
}

/// A folder's project: its repo's own folder, the folder itself when it is no repo.
pub(crate) fn project_of(folder: &str) -> String {
    crate::project_settings::main_folder(folder).unwrap_or_else(|| folder.trim_end_matches('/').to_string())
}

/// Every project that has rules or choices stored: the folder its rules were
/// last written from, and the key they are filed under — kept, since that
/// folder may be gone and a key is not worked out from a folder that is.
fn stored_projects(root: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(root.join("projects")) else { return Vec::new() };
    let mut stored: Vec<(String, String)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = std::fs::read_to_string(entry.path().join(PATH_FILE)).ok()?.trim().to_string();
            let key = entry.file_name().to_str()?.to_string();
            (!path.is_empty()).then_some((path, key))
        })
        .collect();
    stored.sort();
    stored
}

fn sets_path(root: &Path, folder: &str) -> PathBuf {
    root.join("projects").join(format!("{}.json", project_key(folder)))
}

/// A rule's name: what its file is called, so nothing that could leave the folder.
pub fn valid_name(name: &str) -> bool {
    let is_sized = !name.is_empty() && name.len() <= 64;
    is_sized && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn rule_path(root: &Path, project: Option<&str>, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err(format!("nombre de regla inválido: {name}"));
    }
    Ok(folder_of(root, project).join(format!("{name}.md")))
}

// ---- a scope's rules: `project` None is global ----

pub fn list(project: Option<&str>) -> Vec<String> {
    store_root().map(|root| list_in(&root, project)).unwrap_or_default()
}

pub fn read(project: Option<&str>, name: &str) -> Result<String, String> {
    read_in(&store_root()?, project, name)
}

pub fn save(project: Option<&str>, name: &str, content: &str) -> Result<(), String> {
    save_in(&store_root()?, project, name, content)
}

pub fn delete(project: Option<&str>, name: &str) -> Result<(), String> {
    delete_in(&store_root()?, project, name)
}

fn list_in(root: &Path, project: Option<&str>) -> Vec<String> {
    list_dir(&folder_of(root, project))
}

/// The rules in one folder of rules, by name.
fn list_dir(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".md").map(str::to_string))
        .filter(|name| valid_name(name))
        .collect();
    names.sort();
    names
}

fn read_in(root: &Path, project: Option<&str>, name: &str) -> Result<String, String> {
    std::fs::read_to_string(rule_path(root, project, name)?).map_err(|e| e.to_string())
}

fn save_in(root: &Path, project: Option<&str>, name: &str, content: &str) -> Result<(), String> {
    let path = rule_path(root, project, name)?;
    remember_project(root, project)?;
    std::fs::create_dir_all(folder_of(root, project)).map_err(|e| e.to_string())?;
    std::fs::write(path, content).map_err(|e| e.to_string())
}

/// Deletes a rule; a project's is also dropped from what its tasks and reviews use.
fn delete_in(root: &Path, project: Option<&str>, name: &str) -> Result<(), String> {
    match std::fs::remove_file(rule_path(root, project, name)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    match project {
        Some(folder) => overview::forget_in(root, folder, name),
        None => Ok(()),
    }
}

// ---- which of its own a project uses ----

pub fn sets(folder: &str) -> RuleSets {
    store_root().map(|root| sets_in(&root, folder)).unwrap_or_default()
}

pub fn save_sets(folder: &str, sets: &RuleSets) -> Result<(), String> {
    save_sets_in(&store_root()?, folder, sets)
}

fn sets_in(root: &Path, folder: &str) -> RuleSets {
    sets_file(&sets_path(root, folder))
}

fn sets_file(path: &Path) -> RuleSets {
    let Ok(raw) = std::fs::read_to_string(path) else { return RuleSets::default() };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_sets_in(root: &Path, folder: &str, sets: &RuleSets) -> Result<(), String> {
    if let Some(bad) = sets.task.iter().chain(&sets.review).find(|name| !valid_name(name)) {
        return Err(format!("nombre de regla inválido: {bad}"));
    }
    remember_project(root, Some(folder))?;
    let path = sets_path(root, folder);
    std::fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string_pretty(sets).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

// ---- what a worktree gets ----

fn section(name: &str, content: &str) -> String {
    format!("<!-- rule: {name} -->\n{}\n", content.trim())
}

/// Every global rule, then the project's chosen for `kind` in their order, as
/// one text. Chosen names with no file are skipped: a deleted rule must not
/// stop a task being made.
fn compose(root: &Path, repo: &str, kind: Kind) -> String {
    let global = list_in(root, None).into_iter().filter_map(|name| Some(section(&name, &read_in(root, None, &name).ok()?)));
    let chosen = sets_in(root, repo);
    let own = chosen.of(kind).iter().filter_map(|name| Some(section(name, &read_in(root, Some(repo), name).ok()?)));
    global.chain(own).collect::<Vec<_>>().join("\n")
}

/// The rules of `repo` for a `kind` worktree, as one text: what an agent
/// without a file convention of its own is given in its prompt.
pub fn for_worktree(repo: &str, kind: Kind) -> String {
    store_root().map(|root| compose(&root, repo, kind)).unwrap_or_default()
}

/// Writes the rules of `repo` for a `kind` worktree into `worktree`.
pub fn apply(repo: &str, worktree: &Path, kind: Kind) -> Result<Applied, String> {
    apply_in(&store_root()?, repo, worktree, kind)
}

fn apply_in(root: &Path, repo: &str, worktree: &Path, kind: Kind) -> Result<Applied, String> {
    worktree::write_into(worktree, &compose(root, repo, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{commit_file, repo, run};

    fn store(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new().prefix(&format!("bento-rules-{name}-")).tempdir().unwrap()
    }

    fn git_repo(name: &str) -> (crate::test_support::TestRepo, String) {
        let main = repo(name);
        commit_file(&main.0, "x", "init");
        let path = main.0.to_string_lossy().to_string();
        (main, path)
    }

    #[test]
    fn a_rule_saved_reads_back_and_is_listed_in_its_scope_only() {
        let root = store("scopes");
        save_in(root.path(), None, "roma", "# Roma\n").unwrap();
        save_in(root.path(), Some("/code/ivoz"), "ivoz", "# Ivoz\n").unwrap();

        assert_eq!(list_in(root.path(), None), vec!["roma"]);
        assert_eq!(list_in(root.path(), Some("/code/ivoz/")), vec!["ivoz"]);
        assert!(list_in(root.path(), Some("/code/aps")).is_empty(), "a project's rules are not another's");
        assert_eq!(read_in(root.path(), Some("/code/ivoz"), "ivoz").unwrap(), "# Ivoz\n");

        delete_in(root.path(), None, "roma").unwrap();
        delete_in(root.path(), None, "roma").unwrap();
        assert!(list_in(root.path(), None).is_empty());
    }

    #[test]
    fn a_remote_is_the_same_project_however_it_is_written() {
        for url in [
            "git@github.com:Irontec/isbc.git",
            "https://github.com/irontec/isbc.git",
            "https://user@github.com/irontec/isbc/",
            "ssh://git@github.com:22/irontec/isbc.git",
        ] {
            assert_eq!(normalize_remote(url), "github.com/irontec/isbc", "{url}");
        }
    }

    #[test]
    fn two_clones_of_one_remote_anywhere_share_their_rules() {
        let root = store("clones");
        let (mine, mine_path) = git_repo("rules-clone-a");
        let (theirs, theirs_path) = git_repo("rules-clone-b");
        for clone in [&mine.0, &theirs.0] {
            run(clone, &["remote", "add", "origin", "git@github.com:irontec/isbc.git"]);
        }
        save_in(root.path(), Some(&mine_path), "isbc", "x").unwrap();

        assert_eq!(list_in(root.path(), Some(&theirs_path)), vec!["isbc"]);
        let (other, other_path) = git_repo("rules-clone-c");
        run(&other.0, &["remote", "add", "origin", "git@github.com:irontec/aps.git"]);
        assert!(list_in(root.path(), Some(&other_path)).is_empty(), "another remote is another project");
    }

    #[test]
    fn a_repo_with_no_remote_is_its_folder() {
        let (main, path) = git_repo("rules-no-remote");
        assert_eq!(identity(&path), main.0.canonicalize().unwrap().to_string_lossy());
    }

    #[test]
    fn a_name_that_could_leave_the_folder_is_refused() {
        let root = store("names");
        for bad in ["", "../x", "a/b", "a.b", "con espacio"] {
            assert!(save_in(root.path(), None, bad, "x").is_err(), "{bad:?}");
        }
        let sets = RuleSets { task: vec!["../x".into()], review: vec![] };
        assert!(save_sets_in(root.path(), "/code/x", &sets).is_err());
    }

    #[test]
    fn a_project_keeps_its_sets_and_others_have_none() {
        let root = store("sets");
        let sets = RuleSets { task: vec!["a".into(), "b".into()], review: vec!["c".into()] };
        save_sets_in(root.path(), "/code/ivoz/", &sets).unwrap();
        assert_eq!(sets_in(root.path(), "/code/ivoz"), sets);
        assert_eq!(sets_in(root.path(), "/code/other"), RuleSets::default());
    }

    #[test]
    fn global_rules_come_first_for_every_project_then_its_own_in_order() {
        let root = store("compose");
        save_in(root.path(), None, "roma", "mine").unwrap();
        save_in(root.path(), Some("/code/ivoz"), "b", "second").unwrap();
        save_in(root.path(), Some("/code/ivoz"), "a", "first").unwrap();
        let sets = RuleSets { task: vec!["a".into(), "gone".into(), "b".into()], review: vec![] };
        save_sets_in(root.path(), "/code/ivoz", &sets).unwrap();

        assert_eq!(
            compose(root.path(), "/code/ivoz", Kind::Task),
            "<!-- rule: roma -->\nmine\n\n<!-- rule: a -->\nfirst\n\n<!-- rule: b -->\nsecond\n"
        );
        assert_eq!(compose(root.path(), "/code/ivoz", Kind::Review), "<!-- rule: roma -->\nmine\n");
        assert_eq!(compose(root.path(), "/code/aps", Kind::Task), "<!-- rule: roma -->\nmine\n");
    }

    #[test]
    fn a_task_worktree_gets_the_rules_in_every_agents_form_and_git_ignores_them() {
        let root = store("apply");
        let main = repo("rules-apply");
        std::fs::write(main.0.join("AGENTS.md"), "# Repo rules\n").unwrap();
        run(&main.0, &["add", "AGENTS.md"]);
        commit_file(&main.0, "x", "init");
        let repo_path = main.0.to_string_lossy().to_string();
        save_in(root.path(), Some(&repo_path), "ivoz", "Use EntityTools to write.").unwrap();
        save_in(root.path(), Some(&repo_path), "review", "Check scope.").unwrap();
        let sets = RuleSets { task: vec!["ivoz".into()], review: vec!["review".into()] };
        save_sets_in(root.path(), &repo_path, &sets).unwrap();

        let applied = apply_in(root.path(), &repo_path, &main.0, Kind::Task).unwrap();

        assert_eq!(applied.written.len(), 4);
        let rules = std::fs::read_to_string(main.0.join(RULES_FILE)).unwrap();
        assert!(rules.contains("Use EntityTools to write.") && !rules.contains("Check scope."));
        assert!(std::fs::read_to_string(main.0.join("CLAUDE.local.md")).unwrap().contains("@.bento/RULES.md"));
        let opencode: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(main.0.join("opencode.json")).unwrap()).unwrap();
        assert_eq!(opencode["instructions"][0], RULES_FILE);
        let codex = std::fs::read_to_string(main.0.join("AGENTS.override.md")).unwrap();
        let repo_first = codex.find("# Repo rules").unwrap() < codex.find("Use EntityTools").unwrap();
        assert!(repo_first, "Codex reads the override instead of AGENTS.md: it must carry both");
        assert_eq!(run(&main.0, &["status", "--porcelain"]).trim(), "", "nothing of Bento's shows as a change");
    }

    #[test]
    fn a_review_worktree_gets_the_review_rules() {
        let root = store("review");
        let (main, repo_path) = git_repo("rules-review");
        save_in(root.path(), Some(&repo_path), "review", "Check scope.").unwrap();
        save_sets_in(root.path(), &repo_path, &RuleSets { task: vec![], review: vec!["review".into()] }).unwrap();

        apply_in(root.path(), &repo_path, &main.0, Kind::Review).unwrap();

        assert!(std::fs::read_to_string(main.0.join(RULES_FILE)).unwrap().contains("Check scope."));
    }

    #[test]
    fn global_rules_alone_reach_a_project_that_chose_none() {
        let root = store("global-only");
        let (main, repo_path) = git_repo("rules-global");
        save_in(root.path(), None, "roma", "Guard clauses.").unwrap();

        apply_in(root.path(), &repo_path, &main.0, Kind::Review).unwrap();

        assert!(std::fs::read_to_string(main.0.join(RULES_FILE)).unwrap().contains("Guard clauses."));
    }
}
