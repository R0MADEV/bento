import type { Worktree } from '../../core/git/worktree'
import { applyOverview, loadTaskOverview, type TaskOverviewRow, type TaskState } from './taskOverview'

// After a push, a sync or a new PR only the task it was done on changes: its
// row is read again from the core's overview and redrawn, and the list stays
// on screen. Reloading everything blanked the list to "Loading…" and read
// every repo's branches, worktrees and tasks again.

export interface RowRefresh {
  repo: string
  base: string
  state: TaskState
  lastStatuses: Map<string, number>
  lastRunningPaths: Set<string>
  overview?: (repo: string, base: string) => Promise<TaskOverviewRow[]>
  redraw: () => Promise<void>
}

/// Reads `wt`'s row again and redraws; false when the task is no longer in
/// its repo's overview, for the caller to reload the whole list.
export async function refreshTaskRow(wt: Worktree, refresh: RowRefresh): Promise<boolean> {
  const overview = refresh.overview ?? loadTaskOverview
  const rows = await overview(refresh.repo, refresh.base)
  const row = rows.find(candidate => candidate.path === wt.path)
  if (!row) return false
  const { statuses, running } = applyOverview([row], refresh.state)
  refresh.lastStatuses.set(wt.path, statuses.get(wt.path) ?? 0)
  if (running.has(wt.path)) refresh.lastRunningPaths.add(wt.path)
  else refresh.lastRunningPaths.delete(wt.path)
  await refresh.redraw()
  return true
}
