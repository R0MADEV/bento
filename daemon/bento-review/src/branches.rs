//! Las ramas del repositorio: cuál es la principal, cuáles hay en los remotos y
//! cuáles se pueden revisar. Sin UI: lo usan el panel, el daemon y el CLI.

use crate::vcs::{git_cmd, is_safe_branch};

/// Si el directorio es un repositorio de git. Barato y sin efectos: es la
/// primera comprobación de casi todo lo demás.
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

/// La rama principal del repositorio. Primero `origin/HEAD`; si no lo hay
/// (clones sin remoto, remotos sin HEAD), se prueba `main` y se cae a `master`.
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

/// Las ramas de `origin`, sin el prefijo. Es la lista para "¿de dónde sale esta
/// tarea?", donde el remoto se da por supuesto.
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

/// Las ramas de todos los remotos, cualificadas (`daimoxd/feat/foo`), porque
/// con varios remotos el nombre pelado es ambiguo.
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

/// La rama de git que hay que comparar para ver un PR. La del PR es la de
/// quien lo abrió y en tu copia normalmente no existe: lo que sí está es su
/// remota. Pedir el diff contra el nombre a secas no devuelve ningún fichero,
/// y un PR con sesenta y seis se ve vacío.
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
    let has_remote = review_branches(cwd).unwrap_or_default().contains(&remote);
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

/// Las ramas que se pueden revisar: primero las locales (las tareas), después
/// las remotas cualificadas tipo `origin/main`.
pub fn review_branches(cwd: &str) -> Result<Vec<String>, String> {
    let local = for_each_ref(cwd, "refs/heads")?;
    let remote = for_each_ref(cwd, "refs/remotes")?;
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
        // La rama de un PR es la de quien lo abrió: en tu copia no existe,
        // sólo su remota. Pedir el diff contra el nombre a secas no devuelve
        // ningún fichero, que es como se ve un PR vacío sin serlo.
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
        // Recién abierto el PR, un fetch viejo puede no tenerla todavía.
        assert_eq!(super::branch_for(&[], "nueva"), "origin/nueva");
    }

    #[test]
    fn a_branch_ending_the_same_is_not_the_same_branch() {
        // "origin/otra-mi-rama" acaba en "mi-rama" pero no es esa rama.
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
