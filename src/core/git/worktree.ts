// A worktree as the core reads it (`bento_review::worktrees`): its path,
// branch, head, and whether it is the repo's own folder. Parsing git's list is
// Rust's, shared with the daemon and the CLI.
export type { WorktreeInfo as Worktree } from '../../generated/bindings/WorktreeInfo'
