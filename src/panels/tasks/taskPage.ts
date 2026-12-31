import { createEmbeddedWeb, type EmbeddedWeb } from '../web/embeddedWeb'
import { createKeyedInstances, type KeyedInstances } from '../../core/web/keyedInstances'
import { onWorktreeRemoved } from '../../core/web/worktreeRemoved'
import type { WorktreeRef } from '../../core/web/worktreeTab'
import { disposeDetail, setDetailLifecycle, type TasksPanelCtx } from './tasksPanelContext'
import { showDetail } from './tasksPanelHelpers'
import { taskPageRequests } from './taskWeb'

// A task's page right in its detail: one browser per worktree, in that
// worktree's own session. Another detail only hides it, so coming back finds
// its tabs as they were; deleting the worktree (or closing the panel) closes it.
interface PanelPages { pages: KeyedInstances<EmbeddedWeb>, refs: Map<string, WorktreeRef>, stopFollowing: () => void }

const panels = new WeakMap<TasksPanelCtx, PanelPages>()

function pagesOf(ctx: TasksPanelCtx, worktree: WorktreeRef): KeyedInstances<EmbeddedWeb> {
  const found = panels.get(ctx)
  found?.refs.set(worktree.path, worktree)
  if (found) return found.pages
  // Each worktree's browser: its session, its pages found again on demand.
  const refs = new Map<string, WorktreeRef>([[worktree.path, worktree]])
  const pages = createKeyedInstances(path => createEmbeddedWeb('tasks', {
    session: path,
    findPages: () => taskPageRequests(refs.get(path) ?? { path, branch: null }),
  }))
  const stopFollowing = onWorktreeRemoved(path => pages.forget(path))
  panels.set(ctx, { pages, refs, stopFollowing })
  return pages
}

export async function showTaskPage(ctx: TasksPanelCtx, worktree: WorktreeRef): Promise<void> {
  disposeDetail(ctx)
  const { instance: web, isNew } = pagesOf(ctx, worktree).take(worktree.path)
  showDetail(ctx, web.element)
  web.resume()
  setDetailLifecycle(ctx, { dispose: web.pause, pause: web.pause, resume: web.resume })
  // Opened before its stack served anything, it looks for its pages again.
  if (!isNew && web.hasPages()) return
  web.open(await taskPageRequests(worktree))
}

export function disposeTaskPages(ctx: TasksPanelCtx): void {
  const found = panels.get(ctx)
  if (!found) return
  found.stopFollowing()
  found.pages.disposeAll()
  panels.delete(ctx)
}
