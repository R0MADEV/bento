import { invoke } from '@tauri-apps/api/core'

// Aggregate health of a repo's worktrees, shown as progress bars in the sidebar
// footer. Counted by the shared rule (`bento_review::task_badges::task_progress`),
// the CLI's bars too. Unknown status (data not loaded yet) is sent as nothing
// pending, so the bars don't flash red on first paint.

export interface TaskProgress {
  clean: { done: number; total: number }
  synced: { done: number; total: number }
}

export async function taskProgress(
  worktrees: readonly { path: string }[],
  changes: Map<string, number>,
  aheadBehind: Map<string, { ahead: number; behind: number }>,
): Promise<TaskProgress> {
  const tasks = worktrees.map(wt => [changes.get(wt.path) ?? 0, aheadBehind.get(wt.path)?.behind ?? 0])
  const counted = await invoke<{ clean: number; synced: number; total: number }>('task_progress', { tasks })
  return { clean: { done: counted.clean, total: counted.total }, synced: { done: counted.synced, total: counted.total } }
}
