//! Where a repo's worktrees live and what their stacks are called, the one
//! rule every client and crate follows. A worktree is a folder named after
//! its branch inside `<repo>.worktrees/`, beside the repo: the repo's folder
//! stays tidy and two repos can have the same branch. Its stack (compose
//! project, containers) is named after the repo and the branch, so it never
//! meets main's nor another repo's.

use std::path::Path;

/// What the folder holding a repo's worktrees adds to the repo's name.
pub const WORKTREES_SUFFIX: &str = ".worktrees";

/// The last part of `path`, its folder's or file's name; empty for none.
pub fn name_of(path: &Path) -> String {
    let Some(name) = path.file_name() else { return String::new() };
    name.to_string_lossy().into_owned()
}

/// The folder of `repo`'s worktree for `branch`: its slashes made dashes, as
/// a folder name cannot hold one.
pub fn folder(repo: &str, branch: &str) -> String {
    let repo = Path::new(repo.trim_end_matches(['/', '\\']));
    let name = name_of(repo);
    let parent = repo.parent().unwrap_or(repo);
    parent.join(format!("{name}{WORKTREES_SUFFIX}")).join(branch.replace(['/', '\\'], "-")).to_string_lossy().to_string()
}

/// The name of the stack of the worktree at `worktree`: its repo's and its
/// folder's. A worktree made before this rule (beside the repo) keeps its
/// folder's name, so its running stack is still its own.
pub fn stack_name(worktree: &str) -> String {
    let path = Path::new(worktree.trim_end_matches(['/', '\\']));
    let own = name_of(path);
    let holder = match path.parent() {
        Some(parent) => name_of(parent),
        None => String::new(),
    };
    match holder.strip_suffix(WORKTREES_SUFFIX) {
        Some(repo) if !repo.is_empty() => format!("{repo}-{own}"),
        _ => own,
    }
}

/// `stack_name` as Docker Compose takes a project name: lowercase letters,
/// digits, `-` and `_`, starting with a letter or a digit.
pub fn compose_project(worktree: &str) -> String {
    let mut project = String::new();
    for character in stack_name(worktree).to_lowercase().chars() {
        let allowed = character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-' || character == '_';
        if !allowed {
            continue;
        }
        let leads = project.is_empty() && !character.is_ascii_alphanumeric();
        if leads {
            continue;
        }
        project.push(character);
    }
    project
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn expected(parts: &[&str]) -> String {
        let mut path = PathBuf::from("/x");
        for part in parts {
            path.push(part);
        }
        path.to_string_lossy().to_string()
    }

    #[test]
    fn a_worktree_is_named_after_its_branch_inside_its_repo_s_folder() {
        assert_eq!(folder("/x/aps", "feat/aps-222-tests"), expected(&["aps.worktrees", "feat-aps-222-tests"]));
        assert_eq!(folder("/x/aps/", "DEITU-1644-text"), expected(&["aps.worktrees", "DEITU-1644-text"]));
    }

    #[test]
    fn a_stack_is_named_after_its_repo_and_its_branch() {
        let worktree = folder("/x/aps", "feat/login");
        assert_eq!(stack_name(&worktree), "aps-feat-login");
    }

    #[test]
    fn a_worktree_made_beside_the_repo_keeps_its_folder_s_name() {
        assert_eq!(stack_name("/x/deitu-DEITU-1644-text-formatting"), "deitu-DEITU-1644-text-formatting");
        assert_eq!(stack_name("/repo/.worktrees/feat-login"), "feat-login", "a bare .worktrees names no repo");
    }

    #[test]
    fn a_compose_project_is_what_docker_accepts() {
        assert_eq!(compose_project("/x/deitu-DEITU-1644-text-formatting"), "deitu-deitu-1644-text-formatting");
        assert_eq!(compose_project(&folder("/x/My App", "feat/Ñandú.v2")), "myapp-feat-andv2");
        assert_eq!(compose_project("/x/_odd"), "odd");
    }
}
