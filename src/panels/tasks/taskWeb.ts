import { invoke } from '@tauri-apps/api/core'
import { requestWebTab } from '../../core/web/openRequests'
import type { TabRequest } from '../../core/web/webTabs'
import { worktreePagesRequests, type StackPage, type WorktreeRef } from '../../core/web/worktreeTab'
import type { TaskPages } from '../../generated/bindings/TaskPages'

// A worktree's pages as tabs: every page its running stack serves and every
// port its terminals' servers listen on (a project without Docker), each in
// its tab of the worktree's session; with none, one blank tab of that session.
export async function taskPageRequests(worktree: WorktreeRef): Promise<TabRequest[]> {
  const found = await invoke<TaskPages>('docker_task_pages', { path: worktree.path }).catch(() => null)
  const pages: StackPage[] = found?.pages ?? []
  return worktreePagesRequests(worktree, pages)
}

// The same pages in the web panel.
export async function openTaskInWeb(worktree: WorktreeRef): Promise<void> {
  for (const request of await taskPageRequests(worktree)) requestWebTab(request)
}
