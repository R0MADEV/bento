import { invoke } from '@tauri-apps/api/core'
import type { WorktreeInfo } from '../../generated/bindings/WorktreeInfo'
import { createKeyedInstances } from '../../core/web/keyedInstances'
import { onWorktreeRemoved } from '../../core/web/worktreeRemoved'
import type { WorktreeRef } from '../../core/web/worktreeTab'
import { createEmbeddedWeb, type EmbeddedWeb } from '../web/embeddedWeb'
import { taskPageRequests } from '../tasks/taskWeb'
import { reviewT } from './i18n'
import { reviewPageHead } from './reviewPageHead'

// "Open its page": the environment of the branch under review, right where
// its diff is, in Bento's browser. One browser per worktree, in that
// worktree's own session (which worktree runs the branch is the core's,
// `bento_review::worktrees::worktree_of_branch`). "Back to the diff" only hides it, so its tabs
// stay as they were; deleting the worktree or closing the panel closes it.

export interface ReviewPageDeps {
  getRepoPath: () => string
  getSelectedBranch: () => string
  // The review's detail: the diff, its search and its bars.
  detail: HTMLElement
  // Shows a message where the diff is.
  tell: (message: string) => void
}

export interface ReviewPage {
  open: () => Promise<void>
  // Shows `worktree`'s page, `label` naming it in the head.
  openWorktree: (worktree: WorktreeRef, label: string) => Promise<void>
  close: () => void
  dispose: () => void
}

interface WorktreePage { web: EmbeddedWeb, wrap: HTMLElement, label: HTMLElement, dispose: () => void }

const SHOWING_PAGE = 'review-detail--page'

export function buildReviewPage(deps: ReviewPageDeps): ReviewPage {
  let shown: WorktreePage | null = null
  let shownPath = ''

  const close = (): void => {
    if (!shown) return
    shown.web.pause()
    shown.wrap.remove()
    shown = null
    shownPath = ''
    deps.detail.classList.remove(SHOWING_PAGE)
  }

  // Each worktree's browser: its session, its pages found again on demand.
  const refs = new Map<string, WorktreeRef>()
  const makePage = (path: string): WorktreePage => {
    const web = createEmbeddedWeb('review', {
      session: path,
      findPages: () => taskPageRequests(refs.get(path) ?? { path, branch: null }),
    })
    const wrap = document.createElement('div')
    wrap.className = 'review-page'
    const { head, label } = reviewPageHead(close)
    wrap.append(head, web.element)
    return { web, wrap, label, dispose: web.dispose }
  }

  const pages = createKeyedInstances(makePage)
  const forget = (path: string): void => {
    if (shownPath === path) close()
    pages.forget(path)
  }
  const stopFollowing = onWorktreeRemoved(forget)

  const open = async (): Promise<void> => {
    const repo = deps.getRepoPath()
    const branch = deps.getSelectedBranch()
    if (!repo) { deps.tell(reviewT('openRepoFirst')); return }
    if (!branch) { deps.tell(reviewT('selectBranchFirst')); return }
    const worktree = await invoke<WorktreeInfo | null>('git_worktree_of_branch', { repo, branch }).catch(() => null)
    if (!worktree) { deps.tell(reviewT('noWorktreeForPage', { branch })); return }
    await openWorktree({ path: worktree.path, branch: worktree.branch }, branch)
  }

  const openWorktree = async (worktree: WorktreeRef, label: string): Promise<void> => {
    close()
    refs.set(worktree.path, worktree)
    const { instance: page, isNew } = pages.take(worktree.path)
    page.label.textContent = label
    deps.detail.classList.add(SHOWING_PAGE)
    deps.detail.append(page.wrap)
    page.web.resume()
    shown = page
    shownPath = worktree.path
    if (!isNew && page.web.hasPages()) return
    page.web.open(await taskPageRequests(worktree))
  }

  const dispose = (): void => {
    close()
    stopFollowing()
    pages.disposeAll()
  }

  return { open, openWorktree, close, dispose }
}
