import { invoke } from '@tauri-apps/api/core'
import type { CommitEntry, CommitFile, CommitRecommendation, GitStatus, WorktreeInfo } from '../../core/git/gitTypes'
import type { FixupTarget } from '../../generated/bindings/FixupTarget'
import type { GitOperation } from '../../generated/bindings/GitOperation'
import type { OperationStatus } from '../../generated/bindings/OperationStatus'
import type { PlannedCommit } from '../../generated/bindings/PlannedCommit'
import type { RebasePreview } from '../../generated/bindings/RebasePreview'

const emptyStatus = (): GitStatus => ({ raw: '', staged: 0, unstaged: 0, untracked: 0, total: 0 })

export interface AheadBehind { ahead: number; behind: number }

export const taskGit = {
  fixupTargets: (path: string, base: string, patch: string, files?: string[]): Promise<FixupTarget[]> =>
    invoke<FixupTarget[]>('git_fixup_targets', { path, base, patch, files: files ?? null }),

  worktrees: (repo: string): Promise<WorktreeInfo[]> => invoke<WorktreeInfo[]>('git_task_worktrees', { repo }),
  status: (path: string): Promise<GitStatus> => invoke<GitStatus>('git_status', { path }),
  safeStatus: (path: string): Promise<GitStatus> => invoke<GitStatus>('git_status', { path }).catch(emptyStatus),
  // Counted by the core; nothing to count when origin has no such base.
  aheadBehind: (path: string, base: string): Promise<AheadBehind> =>
    invoke<AheadBehind>('git_ahead_behind', { path, base }).catch(() => ({ ahead: 0, behind: 0 })),
  remoteBranches: (repo: string): Promise<string[]> => invoke<string[]>('git_remote_branches', { repo }),
  log: (path: string, limit = 50): Promise<CommitEntry[]> =>
    invoke<CommitEntry[]>('git_log', { path, limit, noMerges: false }),
  rebaseLog: (path: string, base: string): Promise<CommitEntry[]> =>
    invoke<CommitEntry[]>('git_rebase_log', { path, base }),
  rebasePreview: (plan: PlannedCommit[]): Promise<RebasePreview> => invoke<RebasePreview>('git_rebase_preview', { plan }),
  startRebase: (path: string, base: string, plan: PlannedCommit[]): Promise<void> =>
    invoke<void>('git_rebase_start', { path, base, plan }),
  mergeLog: (path: string, base: string): Promise<CommitEntry[]> =>
    invoke<CommitEntry[]>('git_merge_log', { path, base }),
  files: (path: string, hash: string): Promise<CommitFile[]> =>
    invoke<CommitFile[]>('git_show_files', { path, hash }),
  recommendations: (path: string, base: string, files: string[]): Promise<CommitRecommendation[]> =>
    invoke<CommitRecommendation[]>('git_recommend_commits', { path, base, files }),
  blameRecommendations: (path: string, base: string, patch: string): Promise<CommitRecommendation[]> =>
    invoke<CommitRecommendation[]>('git_blame_recommend', { path, base, patch }),

  // What was done to the task, from here or from the CLI, filed by the core.
  operations: (path: string): Promise<GitOperation[]> => invoke<GitOperation[]>('git_operations', { path }),
  // A log that cannot be written does not undo what git already did.
  recordOperation: (path: string, operation: string, status: OperationStatus, detail: string): Promise<void> =>
    invoke<void>('git_operation_record', { path, operation, status, detail }).catch(() => {}),
  clearOperations: (path: string): Promise<void> => invoke<void>('git_operations_clear', { path }),
}

export function commitFilesRaw(files: CommitFile[]): string {
  return files.map(file => [file.status, ...file.paths].join('\t')).join('\n')
}

export function recommendationMap(items: CommitRecommendation[]): Map<string, { score: number; files: string[] }> {
  return new Map(items.map(item => [item.hash, { score: item.score, files: item.files }]))
}
