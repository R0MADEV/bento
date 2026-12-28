//! What every client shows and does with the rules, decided once here so the
//! desktop panel, the CLI and the phone only paint it: the global rules, the
//! project's own, and for its tasks and its reviews which are chosen, in what
//! order; choosing and unchoosing; writing them again into its open tasks.

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::{list_dir, list_in, project_key, project_of, save_sets_in, sets_file, sets_in, stored_projects, store_root, valid_name, Applied, Kind, RuleSets};

/// One of the project's rules for a kind: `position` (from 1) when chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub name: String,
    pub position: Option<usize>,
}

/// One project's rules, for a client that shows one: the CLI. Without a project, only `global`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// The project asked about, by its repo's own folder: a task's worktree
    /// is its project's, so it shows and gets that project's rules.
    pub current: Option<String>,
    pub global: Vec<String>,
    pub project: Vec<String>,
    pub task: Vec<Choice>,
    pub review: Vec<Choice>,
}

/// The chosen first, in their order, then the rest; chosen names whose file is
/// gone are left out.
fn choices(chosen: &[String], names: &[String]) -> Vec<Choice> {
    let picked = chosen.iter().filter(|name| names.contains(name));
    let picked: Vec<Choice> = picked.enumerate().map(|(index, name)| Choice { name: name.clone(), position: Some(index + 1) }).collect();
    let rest = names.iter().filter(|name| !chosen.contains(name)).map(|name| Choice { name: name.clone(), position: None });
    picked.into_iter().chain(rest).collect()
}

pub fn overview(project: Option<&str>) -> Overview {
    store_root().map(|root| overview_in(&root, project)).unwrap_or_default()
}


fn overview_in(root: &Path, project: Option<&str>) -> Overview {
    let global = list_in(root, None);
    let Some(folder) = project else { return Overview { global, ..Overview::default() } };
    let names = list_in(root, Some(folder));
    let sets = sets_in(root, folder);
    Overview { global, task: choices(&sets.task, &names), review: choices(&sets.review, &names), project: names, current: Some(project_of(folder)) }
}

/// One project in the tree: its rules, and which its tasks and reviews use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRules {
    pub path: String,
    pub name: String,
    pub rules: Vec<String>,
    pub task: Vec<Choice>,
    pub review: Vec<Choice>,
}

/// Every project with all its rules, and the global ones apart: what the Rules
/// panel paints. `current` is the project of the folder asked about, a task's
/// worktree included.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tree {
    pub global: Vec<String>,
    pub projects: Vec<ProjectRules>,
    pub current: Option<String>,
}

/// Bento's projects (`bento_core::task_repos`) and any other with rules stored.
pub fn tree(folder: Option<&str>) -> Tree {
    let known = bento_core::task_repos::list().unwrap_or_default();
    store_root().map(|root| tree_in(&root, &known, folder)).unwrap_or_default()
}

fn tree_in(root: &Path, known: &[String], folder: Option<&str>) -> Tree {
    let current = folder.map(project_of);
    // One row per project, not per folder: clones sharing a remote are one.
    // Where it is now (known, or the one asked about) is the folder shown;
    // one whose folder is gone is found by the key its rules are filed under.
    let here = known.iter().map(|path| path.trim_end_matches('/').to_string()).chain(current.clone());
    let mut rows: Vec<(String, String)> = Vec::new();
    let here = here.map(|path| {
        let key = project_key(&path);
        (path, key)
    });
    for (path, key) in here.chain(stored_projects(root)) {
        if !rows.iter().any(|(_, have)| have == &key) {
            rows.push((path, key));
        }
    }
    let projects = rows
        .into_iter()
        .map(|(path, key)| {
            let rules = list_dir(&root.join("projects").join(&key));
            let sets = sets_file(&root.join("projects").join(format!("{key}.json")));
            let name = bento_core::task_repos::project_name(&path).to_string();
            ProjectRules { task: choices(&sets.task, &rules), review: choices(&sets.review, &rules), rules, name, path }
        })
        .collect();
    Tree { global: list_in(root, None), projects, current }
}

/// Chooses `name` for `kind` (last in the order) or drops it.
pub fn choose(project: &str, kind: Kind, name: &str, chosen: bool) -> Result<RuleSets, String> {
    choose_in(&store_root()?, project, kind, name, chosen)
}

fn choose_in(root: &Path, project: &str, kind: Kind, name: &str, chosen: bool) -> Result<RuleSets, String> {
    if !valid_name(name) {
        return Err(format!("nombre de regla inválido: {name}"));
    }
    let mut sets = sets_in(root, project);
    let list = match kind {
        Kind::Task => &mut sets.task,
        Kind::Review => &mut sets.review,
    };
    list.retain(|have| have != name);
    if chosen {
        list.push(name.to_string());
    }
    save_sets_in(root, project, &sets)?;
    Ok(sets)
}

/// Drops `name` from both of the project's choices: after its file is deleted.
pub(super) fn forget_in(root: &Path, project: &str, name: &str) -> Result<(), String> {
    let mut sets = sets_in(root, project);
    let had = sets.task.iter().chain(&sets.review).any(|have| have == name);
    if !had {
        return Ok(());
    }
    sets.task.retain(|have| have != name);
    sets.review.retain(|have| have != name);
    save_sets_in(root, project, &sets)
}

/// Writes the project's task rules again into each of its open tasks, after
/// they were edited. One result per task, by its folder.
pub fn apply_open_tasks(project: &str) -> Vec<(String, Result<Applied, String>)> {
    crate::worktrees::list(project)
        .into_iter()
        .filter(|worktree| !worktree.is_main)
        .map(|worktree| {
            let applied = super::apply(project, Path::new(&worktree.path), Kind::Task);
            (worktree.path, applied)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::save_in;
    use super::*;

    fn store(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new().prefix(&format!("bento-rules-overview-{name}-")).tempdir().unwrap()
    }

    #[test]
    fn a_project_sees_the_global_rules_and_only_its_own_with_the_chosen_first() {
        let root = store("view");
        save_in(root.path(), None, "roma", "x").unwrap();
        for name in ["a", "b", "c"] {
            save_in(root.path(), Some("/code/ivoz"), name, "x").unwrap();
        }
        save_in(root.path(), Some("/code/aps"), "aps", "x").unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Task, "c", true).unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Task, "a", true).unwrap();

        let view = overview_in(root.path(), Some("/code/ivoz"));

        assert_eq!(view.global, vec!["roma"]);
        assert_eq!(view.project, vec!["a", "b", "c"]);
        let task: Vec<(&str, Option<usize>)> = view.task.iter().map(|c| (c.name.as_str(), c.position)).collect();
        assert_eq!(task, vec![("c", Some(1)), ("a", Some(2)), ("b", None)]);
        assert!(view.review.iter().all(|choice| choice.position.is_none()));
    }

    #[test]
    fn a_tasks_worktree_shows_its_projects_rules() {
        let root = store("worktree");
        let main = crate::test_support::repo("rules-worktree");
        crate::test_support::commit_file(&main.0, "x", "init");
        let task = main.0.with_file_name(format!("{}-task", main.0.file_name().unwrap().to_string_lossy()));
        let _cleanup = crate::test_support::TestRepo(task.clone());
        crate::test_support::run(&main.0, &["worktree", "add", "-qb", "feat/task", task.to_str().unwrap()]);
        let repo_path = main.0.canonicalize().unwrap().to_string_lossy().to_string();
        save_in(root.path(), Some(&repo_path), "own", "x").unwrap();

        let view = overview_in(root.path(), Some(task.to_str().unwrap()));

        assert_eq!(view.current.as_deref(), Some(repo_path.as_str()));
        assert_eq!(view.project, vec!["own"]);
    }

    #[test]
    fn the_tree_has_bentos_projects_and_any_other_with_rules_each_with_all_its_own() {
        let root = store("tree");
        save_in(root.path(), None, "roma", "x").unwrap();
        save_in(root.path(), Some("/code/isbc"), "isbc", "x").unwrap();
        save_in(root.path(), Some("/code/ivoz"), "b", "x").unwrap();
        save_in(root.path(), Some("/code/ivoz"), "a", "x").unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Review, "b", true).unwrap();

        let tree = tree_in(root.path(), &["/code/ivoz".into(), "/code/aps/".into()], None);

        assert_eq!(tree.global, vec!["roma"]);
        let shown: Vec<(&str, &str, Vec<&str>)> = tree.projects.iter().map(|p| (p.path.as_str(), p.name.as_str(), p.rules.iter().map(String::as_str).collect())).collect();
        assert_eq!(shown, vec![
            ("/code/ivoz", "ivoz", vec!["a", "b"]),
            ("/code/aps", "aps", vec![]),
            ("/code/isbc", "isbc", vec!["isbc"]),
        ]);
        assert_eq!(tree.projects[0].review[0], Choice { name: "b".into(), position: Some(1) });
        assert_eq!(tree.current, None);
    }

    #[test]
    fn a_project_whose_folder_is_gone_still_shows_its_rules() {
        let root = store("gone");
        let gone = "/nowhere/deleted-repo";
        save_in(root.path(), Some(gone), "kept", "x").unwrap();
        let key = super::super::project_key(gone);
        std::fs::write(root.path().join("projects").join(&key).join("PATH"), "/nowhere/deleted-repo").unwrap();

        let tree = tree_in(root.path(), &[], None);

        assert_eq!(tree.projects.len(), 1);
        assert_eq!(tree.projects[0].rules, vec!["kept"]);
    }

    #[test]
    fn without_a_project_only_the_global_rules_are_shown() {
        let root = store("global");
        save_in(root.path(), None, "roma", "x").unwrap();
        assert_eq!(overview_in(root.path(), None), Overview { global: vec!["roma".into()], ..Overview::default() });
    }

    #[test]
    fn choosing_again_moves_a_rule_last_and_unchoosing_drops_it() {
        let root = store("choose");
        choose_in(root.path(), "/code/ivoz", Kind::Review, "a", true).unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Review, "b", true).unwrap();
        assert_eq!(choose_in(root.path(), "/code/ivoz", Kind::Review, "a", true).unwrap().review, vec!["b", "a"]);
        assert_eq!(choose_in(root.path(), "/code/ivoz", Kind::Review, "b", false).unwrap().review, vec!["a"]);
        assert!(choose_in(root.path(), "/code/ivoz", Kind::Review, "../x", true).is_err());
    }

    #[test]
    fn a_deleted_rule_is_forgotten_by_both_choices() {
        let root = store("forget");
        save_in(root.path(), Some("/code/ivoz"), "a", "x").unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Task, "a", true).unwrap();
        choose_in(root.path(), "/code/ivoz", Kind::Review, "a", true).unwrap();

        super::super::delete_in(root.path(), Some("/code/ivoz"), "a").unwrap();

        assert_eq!(sets_in(root.path(), "/code/ivoz"), RuleSets::default());
    }
}
