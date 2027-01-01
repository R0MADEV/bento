//! A review done by an agent in a terminal, as a task's agents work: in the
//! task of the branch reviewed (made if there is none), where whatever the
//! review finds can be fixed, committed and pushed. The agent reads what to
//! do from a brief beside the code and writes its report beside it, where
//! the daemon picks it up; neither is ever committed.

use std::path::{Path, PathBuf};

use crate::rules::Kind;
use crate::worktree::git_output;

/// The folder in the task the brief and the reports go in. Kept out of git
/// by the repo's own exclude list, so no task ever commits it.
pub const DIR: &str = ".bento-review";

/// The folder a worktree for `branch` gets, as every worktree does
/// (`bento_core::worktree_names::folder`).
pub fn task_path_for(repo: &str, branch: &str) -> String {
    bento_core::worktree_names::folder(repo, branch)
}

fn has_ref(repo: &Path, reference: &str) -> bool {
    git_output(repo, &["rev-parse", "--verify", "--quiet", reference]).is_ok()
}

/// The local branch for what the review names: a remote one (`origin/x`)
/// is worked on as `x`, following it. Anything else is already local.
fn local_name(repo: &Path, branch: &str) -> String {
    let Some(name) = branch.strip_prefix("origin/") else { return branch.to_string() };
    match has_ref(repo, &format!("refs/remotes/{branch}")) {
        true => name.to_string(),
        false => branch.to_string(),
    }
}

/// Where the review of `branch` is done: the folder that already has it
/// checked out, or a new task for it. Without a branch it is the changes not
/// yet committed, which are in `repo` itself.
pub fn ensure_task(repo: &str, branch: Option<&str>) -> Result<String, String> {
    let Some(asked) = branch else { return Ok(repo.to_string()) };
    if !crate::vcs::is_safe_branch(asked) {
        return Err(format!("rama inválida: {asked}"));
    }
    let branch = local_name(Path::new(repo), asked);
    let branch = branch.as_str();
    for worktree in crate::worktrees::list(repo) {
        if worktree.branch.as_deref() == Some(branch) {
            return Ok(worktree.path);
        }
    }
    let path = task_path_for(repo, branch);
    if Path::new(&path).exists() {
        return Err(format!("ya existe {path} y no tiene {branch}"));
    }
    let root = Path::new(repo);
    if has_ref(root, &format!("refs/heads/{branch}")) {
        crate::worktree_add::add_worktree(repo, &path, &[&path, branch], Kind::Review)?;
        return made_by_review(path);
    }
    // A colleague's branch, only on the remote: a local one that follows it,
    // so a fix can be pushed back to the pull request.
    let remote = format!("origin/{branch}");
    if !has_ref(root, &format!("refs/remotes/{remote}")) {
        return Err(format!("la rama {branch} no existe ni en local ni en origin"));
    }
    crate::worktree_add::add_worktree(repo, &path, &["--track", "-b", branch, &path, &remote], Kind::Review)?;
    made_by_review(path)
}

/// A worktree the review made is Tech Review's, listed there and not in
/// Tasks (`crate::worktree_origin`).
fn made_by_review(path: String) -> Result<String, String> {
    crate::worktree_origin::mark_review(&path)?;
    Ok(path)
}

/// Keeps `DIR` out of git in every worktree of the repo: the exclude list
/// lives in the shared git folder, so this is done once per repo.
fn exclude_dir(task: &Path) -> Result<(), String> {
    let common = git_output(task, &["rev-parse", "--git-common-dir"])?;
    let common = PathBuf::from(common.trim());
    let common = match common.is_absolute() {
        true => common,
        false => task.join(common),
    };
    let exclude = common.join("info").join("exclude");
    let current = std::fs::read_to_string(&exclude).unwrap_or_default();
    let entry = format!("{DIR}/");
    let is_listed = current.lines().any(|line| line.trim() == entry);
    if is_listed {
        return Ok(());
    }
    std::fs::create_dir_all(common.join("info")).map_err(|e| e.to_string())?;
    let separator = match current.is_empty() || current.ends_with('\n') {
        true => "",
        false => "\n",
    };
    std::fs::write(&exclude, format!("{current}{separator}{entry}\n")).map_err(|e| e.to_string())
}

/// Where agent `index` of review `run_id` writes its report, from the task's root.
pub fn report_file(run_id: &str, index: usize) -> String {
    format!("{DIR}/{run_id}-{index}.md")
}

/// Where its brief is, from the task's root.
pub fn brief_file(run_id: &str, index: usize) -> String {
    format!("{DIR}/{run_id}-{index}-brief.md")
}

/// What goes before the review's prompt for an agent that works in a
/// terminal: first of all, where its report goes. At the end of a long
/// brief, after "write the report directly", agents wrote it in the chat
/// and never saved it, and the review never ended.
pub fn opening_instructions(report: &str) -> String {
    format!(
        "# Antes de nada\n\n\
         - Haz la review que se pide abajo. Durante la review no cambies código: solo lee y analiza.\n\
         - **Al terminar, guarda el informe completo en `{report}`** (créalo con tu herramienta de escribir ficheros; esa carpeta no se sube a git). Es el único fichero que puedes escribir, y es como Bento sabe que has terminado.\n\
         - Puedes además mostrar el informe aquí. Después quédate esperando: la persona que revisa te leerá y puede pedirte que arregles algo de lo que encontraste.\n\n---\n\n"
    )
}

/// Writes the brief agent `index` reads, and keeps the folder out of git.
pub fn write_brief(task: &str, run_id: &str, index: usize, prompt: &str) -> Result<(), String> {
    let root = Path::new(task);
    exclude_dir(root)?;
    std::fs::create_dir_all(root.join(DIR)).map_err(|e| e.to_string())?;
    let text = format!("{}{prompt}", opening_instructions(&report_file(run_id, index)));
    std::fs::write(root.join(brief_file(run_id, index)), text).map_err(|e| e.to_string())
}

/// The report agent `index` wrote, once it has: None until then.
pub fn read_report(task: &str, run_id: &str, index: usize) -> Option<String> {
    let text = std::fs::read_to_string(Path::new(task).join(report_file(run_id, index))).ok()?;
    let has_text = !text.trim().is_empty();
    has_text.then_some(text)
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The line typed in the terminal's shell that starts `agent` on its brief.
/// Typed rather than run, so it goes through the person's own shell: their
/// aliases and their agent's configuration, lexis included. It says where
/// the report goes too: the first thing the agent reads.
pub fn opening_line(agent: &str, run_id: &str, index: usize) -> String {
    let brief = brief_file(run_id, index);
    let report = report_file(run_id, index);
    let message = quoted(&format!("Lee {brief} y haz la review que pide. Al terminar guarda el informe completo en {report}."));
    match agent {
        "codex" => format!("codex {message}"),
        "opencode" => format!("opencode --prompt {message}"),
        _ => format!("claude {message}"),
    }
}

/// What every report starts with, as the review's prompt asks for it.
pub const VERDICT: &str = "Veredicto";

/// Whether an agent's answer is its review's report, not a question or a
/// remark: an agent that only said it in the chat is taken at its word.
pub fn is_report(answer: &str) -> bool {
    answer.contains(VERDICT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    fn repo_with_branches() -> test_support::TestRepo {
        let repo = test_support::repo("review-task");
        test_support::commit_file(&repo.0, "uno", "init");
        test_support::run(&repo.0, &["branch", "-M", "main"]);
        test_support::run(&repo.0, &["branch", "feat/login"]);
        repo
    }

    fn text(path: &Path) -> String {
        path.to_string_lossy().to_string()
    }

    #[test]
    fn a_branch_without_a_task_gets_one_beside_the_repo() {
        let repo = repo_with_branches();
        let task = ensure_task(&text(&repo.0), Some("feat/login")).unwrap();
        assert_eq!(task, task_path_for(&text(&repo.0), "feat/login"));
        assert_eq!(test_support::run(Path::new(&task), &["branch", "--show-current"]).trim(), "feat/login");
        let _ = std::fs::remove_dir_all(&task);
    }

    #[test]
    fn the_worktree_a_review_makes_belongs_to_tech_review() {
        let repo = repo_with_branches();
        let made = ensure_task(&text(&repo.0), Some("feat/login")).unwrap();
        assert_eq!(crate::worktree_origin::of(&made), crate::worktree_origin::Origin::Review);
        let _ = std::fs::remove_dir_all(&made);
    }

    #[test]
    fn a_task_reviewed_stays_in_tasks() {
        let repo = repo_with_branches();
        let task = format!("{}-mine", text(&repo.0));
        test_support::run(&repo.0, &["worktree", "add", "-q", &task, "feat/login"]);
        let reviewed = ensure_task(&text(&repo.0), Some("feat/login")).unwrap();
        assert_eq!(crate::worktree_origin::of(&reviewed), crate::worktree_origin::Origin::Task);
        let _ = std::fs::remove_dir_all(&task);
    }

    #[test]
    fn a_branch_with_a_task_is_reviewed_in_it() {
        let repo = repo_with_branches();
        let first = ensure_task(&text(&repo.0), Some("feat/login")).unwrap();
        let again = ensure_task(&text(&repo.0), Some("feat/login")).unwrap();
        assert_eq!(std::fs::canonicalize(&first).unwrap(), std::fs::canonicalize(&again).unwrap());
        let _ = std::fs::remove_dir_all(&first);
    }

    #[test]
    fn the_uncommitted_changes_are_reviewed_where_they_are() {
        assert_eq!(ensure_task("/r", None).unwrap(), "/r");
    }

    /// The review list names a colleague's branch as the remote does,
    /// `origin/…`: its task is the local branch that follows it.
    #[test]
    fn a_remote_branch_gets_a_local_one_that_follows_it() {
        let repo = repo_with_branches();
        let remote = test_support::repo("review-task-origin");
        test_support::run(&remote.0, &["config", "receive.denyCurrentBranch", "ignore"]);
        test_support::run(&repo.0, &["remote", "add", "origin", &text(&remote.0)]);
        test_support::run(&repo.0, &["push", "-q", "origin", "main:PROVIDER-1-x"]);
        test_support::run(&repo.0, &["fetch", "-q", "origin"]);
        let task = ensure_task(&text(&repo.0), Some("origin/PROVIDER-1-x")).unwrap();
        assert_eq!(task, task_path_for(&text(&repo.0), "PROVIDER-1-x"));
        assert_eq!(test_support::run(Path::new(&task), &["branch", "--show-current"]).trim(), "PROVIDER-1-x");
        let again = ensure_task(&text(&repo.0), Some("origin/PROVIDER-1-x")).unwrap();
        assert_eq!(std::fs::canonicalize(&task).unwrap(), std::fs::canonicalize(&again).unwrap(), "and is found again");
        let _ = std::fs::remove_dir_all(&task);
    }

    #[test]
    fn a_branch_that_is_nowhere_is_refused() {
        let repo = repo_with_branches();
        assert!(ensure_task(&text(&repo.0), Some("feat/nada")).unwrap_err().contains("no existe"));
        assert!(ensure_task(&text(&repo.0), Some("--x")).is_err());
    }

    #[test]
    fn a_branch_with_slashes_makes_one_folder() {
        let folder = |name: &str| std::path::Path::new("/r/app.worktrees").join(name).to_string_lossy().to_string();
        assert_eq!(task_path_for("/r/app", "fix/a/b"), folder("fix-a-b"));
        assert_eq!(task_path_for("/r/app/", "feat/x"), folder("feat-x"));
    }

    #[test]
    fn the_brief_is_written_beside_the_code_and_kept_out_of_git() {
        let repo = repo_with_branches();
        let root = text(&repo.0);
        write_brief(&root, "7", 0, "revisa").unwrap();
        let brief = std::fs::read_to_string(repo.0.join(brief_file("7", 0))).unwrap();
        assert!(brief.starts_with("# Antes de nada"), "the report's place is said first");
        assert!(brief.contains(&report_file("7", 0)) && brief.ends_with("revisa"));
        assert!(test_support::run(&repo.0, &["status", "--porcelain"]).trim().is_empty(), "git does not see it");
        write_brief(&root, "8", 0, "otra").unwrap();
        let exclude = std::fs::read_to_string(repo.0.join(".git/info/exclude")).unwrap();
        assert_eq!(exclude.matches(".bento-review/").count(), 1, "listed once");
    }

    #[test]
    fn a_report_is_there_only_once_written_with_something_in_it() {
        let repo = repo_with_branches();
        let root = text(&repo.0);
        assert_eq!(read_report(&root, "7", 0), None);
        std::fs::create_dir_all(repo.0.join(DIR)).unwrap();
        std::fs::write(repo.0.join(report_file("7", 0)), "  \n").unwrap();
        assert_eq!(read_report(&root, "7", 0), None, "empty is not written yet");
        std::fs::write(repo.0.join(report_file("7", 0)), "# Informe").unwrap();
        assert_eq!(read_report(&root, "7", 0).as_deref(), Some("# Informe"));
    }

    #[test]
    fn each_agent_starts_on_its_brief_as_its_own_cli_takes_a_prompt() {
        assert_eq!(opening_line("claude", "7", 0), "claude 'Lee .bento-review/7-0-brief.md y haz la review que pide. Al terminar guarda el informe completo en .bento-review/7-0.md.'");
        assert!(opening_line("codex", "7", 1).starts_with("codex 'Lee .bento-review/7-1-brief.md"));
        assert!(opening_line("opencode", "7", 0).starts_with("opencode --prompt '"));
    }

    #[test]
    fn only_an_answer_that_reads_as_the_report_is_taken_for_it() {
        assert!(is_report("**Veredicto:** listo para merge\n\n## Hallazgos"));
        assert!(!is_report("¿Quieres que guarde el informe?"));
    }

    #[test]
    fn the_brief_asks_for_no_changes_during_the_review_and_says_where_the_report_goes() {
        let closing = opening_instructions("x.md");
        assert!(closing.contains("no cambies código"));
        assert!(closing.contains("x.md"));
    }
}
