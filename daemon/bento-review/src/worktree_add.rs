//! Making a worktree, the one way every panel does: Tasks' and Tech Review's
//! alike get what git does not carry (submodules, the main checkout's local
//! files) and the project's rules for what they are. Each panel only says how
//! git makes it and whose it is.

use crate::rules::Kind;
use crate::vcs::git_cmd;

/// Runs `git worktree add <args>` in `repo` for the worktree at `path`, then
/// fills it as every worktree is filled: its submodules from main's, main's
/// local files, and the rules of `kind`. The rules are written when they
/// can be: a worktree is made without them.
pub fn add_worktree(repo: &str, path: &str, args: &[&str], kind: Kind) -> Result<(), String> {
    let mut command = vec!["worktree", "add"];
    command.extend_from_slice(args);
    git_cmd(repo, &command)?;
    crate::submodules::bring(repo, path);
    // What git does not carry: the main checkout's local configs and
    // installed dependencies (`bento_core::local_files`).
    bento_core::local_files::bring(path);
    let _ = crate::rules::apply(repo, std::path::Path::new(path), kind);
    Ok(())
}
