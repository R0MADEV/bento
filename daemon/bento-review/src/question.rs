//! Asking a saved review a follow-up question: where the agent answers from
//! and what it is told. Every client asks through the daemon, so these rules
//! live here once instead of in each of them.

use crate::checkpoints::Checkpoint;
use crate::worktree::ReviewBranchContext;

/// Where a fresh agent reads the code a review was about: the reviewed
/// branch at the commit it was reviewed, checked out read-only apart from the
/// working tree. None when the review was of the working tree itself, or the
/// branch can no longer be checked out — the repository is then the best
/// there is. The caller releases it (`worktree::release_managed_context_path`).
pub fn workspace_of(cp: &Checkpoint) -> Option<ReviewBranchContext> {
    let branch = cp.branch.as_deref()?;
    let context = crate::worktree::prepare_branch_context(&cp.cwd, branch, cp.commit.as_deref(), false).ok()?;
    context.managed.then_some(context)
}

/// The question with the saved analysis around it, for an agent that has not
/// seen the review.
pub fn fresh_prompt(cp: &Checkpoint, question: &str) -> String {
    let branch = cp.branch.as_deref().unwrap_or(&cp.base);
    let project = std::path::Path::new(&cp.cwd)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| cp.cwd.clone());
    let analysis = &cp.content;
    format!(
        "Eres un revisor de código experto. Acabas de analizar el diff del proyecto \"{project}\" \
        desde la rama \"{branch}\". Tu análisis previo fue:\n\n\
        <analisis_previo>\n{analysis}\n</analisis_previo>\n\n\
        El desarrollador tiene la siguiente pregunta. Responde en español, de forma concisa y técnica.\n\n\
        Pregunta: {question}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree::release_managed_context_path;
    use std::path::Path;
    use std::process::Command;

    fn git(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git").args(args).current_dir(repo).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// A repository on `main` with two commits; gives back the first one.
    fn repo_with_two_commits(name: &str) -> (std::path::PathBuf, String) {
        let repo = std::env::temp_dir().join(format!("bento-question-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-b", "main"]);
        git(&repo, &["config", "user.name", "Bento Test"]);
        git(&repo, &["config", "user.email", "bento@example.test"]);
        std::fs::write(repo.join("file.txt"), "one\n").unwrap();
        git(&repo, &["add", "file.txt"]);
        git(&repo, &["commit", "-m", "first"]);
        let first = git(&repo, &["rev-parse", "HEAD"]);
        std::fs::write(repo.join("file.txt"), "two\n").unwrap();
        git(&repo, &["commit", "-am", "second"]);
        (repo, first)
    }

    fn checkpoint(cwd: &str, branch: Option<&str>, commit: Option<&str>) -> Checkpoint {
        Checkpoint {
            cwd: cwd.to_string(),
            base: "main".into(),
            content: "## Verdict\nLooks fine.".into(),
            saved_at: String::new(),
            session_id: None,
            session_agent: None,
            branch: branch.map(String::from),
            commit: commit.map(String::from),
            run_id: None, project: None,
        }
    }

    #[test]
    fn a_branch_review_is_asked_about_on_the_commit_it_reviewed() {
        let (repo, first) = repo_with_two_commits("branch");
        let cp = checkpoint(repo.to_str().unwrap(), Some("main"), Some(&first));

        let workspace = workspace_of(&cp).expect("the reviewed branch, checked out");

        assert_eq!(workspace.commit, first);
        assert_eq!(std::fs::read_to_string(Path::new(&workspace.path).join("file.txt")).unwrap(), "one\n");
        release_managed_context_path(Path::new(&workspace.path)).unwrap();
        std::fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn a_working_tree_review_is_asked_about_in_the_repository() {
        let (repo, _) = repo_with_two_commits("tree");
        assert!(workspace_of(&checkpoint(repo.to_str().unwrap(), None, None)).is_none());
        std::fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn a_branch_that_is_gone_is_asked_about_in_the_repository() {
        let (repo, _) = repo_with_two_commits("gone");
        assert!(workspace_of(&checkpoint(repo.to_str().unwrap(), Some("deleted-branch"), None)).is_none());
        std::fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn a_fresh_agent_gets_the_analysis_the_branch_and_the_question() {
        let prompt = fresh_prompt(&checkpoint("/work/bento", Some("feat/x"), None), "why is this risky?");
        assert!(prompt.contains("\"bento\""));
        assert!(prompt.contains("\"feat/x\""));
        assert!(prompt.contains("<analisis_previo>\n## Verdict\nLooks fine.\n</analisis_previo>"));
        assert!(prompt.ends_with("Pregunta: why is this risky?"));
    }
}
