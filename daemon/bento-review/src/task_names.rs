//! How a new task's name becomes its branch and its folder, the rule the
//! app's "Nueva tarea…" follows ("Login Form" → `feat/login-form`, beside the
//! repo as `<repo>-login-form`), shared so the CLI creates the same task.

/// The branch for a task named `name`.
pub fn task_branch(name: &str) -> String {
    let mut slug = String::new();
    for letter in name.to_lowercase().chars() {
        let letter = match letter {
            letter if letter.is_whitespace() || letter == '_' || letter == '/' => '-',
            letter => unaccented(letter),
        };
        let is_kept = letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-';
        let is_second_dash = letter == '-' && slug.ends_with('-');
        if is_kept && !is_second_dash {
            slug.push(letter);
        }
    }
    let slug = slug.trim_matches('-');
    format!("feat/{}", if slug.is_empty() { "task" } else { slug })
}

/// A Latin letter without its accent, as the app gets by decomposing it and
/// dropping the marks. Anything else comes back as it was.
fn unaccented(letter: char) -> char {
    match letter {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// The task's folder: named after its branch, in the repo's worktrees
/// folder (`bento_core::worktree_names::folder`).
pub fn task_path(repo: &str, branch: &str) -> String {
    bento_core::worktree_names::folder(repo, branch)
}

/// Creates the task named `name` in `repo` as the app does: its branch off
/// the repo's main one, in its folder. Returns the folder.
pub fn create_named(repo: &str, name: &str) -> Result<String, String> {
    let branch = task_branch(name);
    let path = task_path(repo, &branch);
    crate::tasks::create_at(repo, &path, &branch, &crate::branches::default_branch(repo))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    #[test]
    fn a_named_task_is_a_worktree_off_the_main_branch_beside_the_repo() {
        let repo = test_support::repo("named-task");
        test_support::commit_file(&repo.0, "uno", "first");
        test_support::run(&repo.0, &["branch", "-M", "main"]);
        let root = repo.0.to_string_lossy().to_string();
        let path = create_named(&root, "Login Form").unwrap();
        let _cleanup = test_support::TestRepo(path.clone().into());
        assert_eq!(path, bento_core::worktree_names::folder(&root, "feat/login-form"));
        let branch = test_support::run(std::path::Path::new(&path), &["rev-parse", "--abbrev-ref", "HEAD"]);
        assert_eq!(branch.trim(), "feat/login-form");
        assert!(create_named(&root, "Login Form").is_err(), "the same name twice is refused");
    }

    #[test]
    fn a_name_becomes_a_feature_branch() {
        assert_eq!(task_branch("Login Form"), "feat/login-form");
        assert_eq!(task_branch("fix/BUG 123"), "feat/fix-bug-123");
        assert_eq!(task_branch("snake_case name"), "feat/snake-case-name");
    }

    #[test]
    fn dashes_never_double_nor_lead_nor_trail() {
        assert_eq!(task_branch("hello--world"), "feat/hello-world");
        assert_eq!(task_branch("!!hello!!"), "feat/hello");
        assert_eq!(task_branch("  a  b  "), "feat/a-b");
    }

    #[test]
    fn accents_keep_their_letter() {
        assert_eq!(task_branch("Añadir conexión"), "feat/anadir-conexion");
        assert_eq!(task_branch("Über Façade crème"), "feat/uber-facade-creme");
    }

    #[test]
    fn a_name_with_nothing_usable_is_a_task() {
        assert_eq!(task_branch("!!!"), "feat/task");
        assert_eq!(task_branch(""), "feat/task");
    }

    #[test]
    fn the_folder_is_the_branch_s_in_the_repo_s_worktrees_folder() {
        let expected = std::path::Path::new("/x/bento.worktrees/feat-login").to_string_lossy().to_string();
        assert_eq!(task_path("/x/bento", "feat/login"), expected);
        assert_eq!(task_path("/x/bento/", "feat/login"), expected);
    }
}
