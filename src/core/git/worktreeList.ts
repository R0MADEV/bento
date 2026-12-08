import { invoke } from '@tauri-apps/api/core'
import type { Worktree } from './worktree'

/**
 * The worktrees matching a free-text query, in their order. Whether one matches
 * (branch or path contains it, ignoring case) is the shared rule's
 * (`bento_review::task_badges::matches_filter`), the one the CLI filters with.
 */
export async function filterWorktrees(worktrees: Worktree[], query: string): Promise<Worktree[]> {
  const tasks = worktrees.map(wt => [wt.branch ?? null, wt.path])
  const matching = new Set(await invoke<number[]>('task_filter', { tasks, query }))
  return worktrees.filter((_, index) => matching.has(index))
}

/**
 * Worktrees bucketed under the repository they belong to, both repos and
 * worktrees kept in the order they appear. A worktree with no recorded repo
 * falls back to the panel's current one.
 */
export function groupWorktreesByRepo(
  worktrees: Worktree[], repoOf: Map<string, string>, fallbackRepo: string,
): Map<string, Worktree[]> {
  const byRepo = new Map<string, Worktree[]>()
  for (const wt of worktrees) {
    const repo = repoOf.get(wt.path) ?? fallbackRepo
    const bucket = byRepo.get(repo) ?? []
    bucket.push(wt)
    byRepo.set(repo, bucket)
  }
  return byRepo
}
