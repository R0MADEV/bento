import { invoke } from '@tauri-apps/api/core'
import type { WorktreeInfo } from '../../generated/bindings/WorktreeInfo'
import { reviewT } from './i18n'

// The worktree Tech Review looks at the branch under review in: the daemon's
// (`review.worktree`), made as a review's when the branch has none, so its
// page and environment open without launching a review or making a task.

export interface SelectedBranch {
  getRepoPath: () => string
  getSelectedBranch: () => string | null
  tell: (text: string) => void
}

/** The selected branch's worktree; null, said why, when there is none to have. */
export async function selectedBranchWorktree(selected: SelectedBranch): Promise<WorktreeInfo | null> {
  const repo = selected.getRepoPath()
  const branch = selected.getSelectedBranch()
  if (!repo) { selected.tell(reviewT('openRepoFirst')); return null }
  if (!branch) { selected.tell(reviewT('selectBranchFirst')); return null }
  try {
    return await invoke<WorktreeInfo>('review_worktree', { repo, branch })
  } catch (error) {
    selected.tell(String(error))
    return null
  }
}
