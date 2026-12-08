import { invoke } from '@tauri-apps/api/core'
import type { WorktreeChange } from '../../generated/bindings/WorktreeChange'

export type { WorktreeChange }

// A worktree's patch and `git status --porcelain`, as its changed files: each
// one's slice of the patch, state and counts. Cut and counted in Rust
// (`bento_review::changes`), the same rule the CLI lists them with.
export function loadWorktreeChanges(patch: string, porcelain = ''): Promise<WorktreeChange[]> {
  return invoke<WorktreeChange[]>('git_changed_files_of', { patch, porcelain })
}
