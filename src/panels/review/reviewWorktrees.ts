import { rowAction } from '../../ui/helpers/iconButton'
import { folderName } from '../../core/folderName'
import { invoke } from '@tauri-apps/api/core'
import { confirm as askConfirm } from '@tauri-apps/plugin-dialog'
import { loadTaskRepos, taskRepos } from '../../core/git/taskRepos'
import { announceWorktreeRemoved } from '../../core/web/worktreeRemoved'
import type { WorktreeInfo } from '../../generated/bindings/WorktreeInfo'
import { reviewT } from './i18n'
import { onReviewRequest } from '../../core/review/openRequests'

// "Review worktrees": the ones Tech Review's reviews made for the branches
// they review, every project's. Which worktrees are a review's is the core's
// (`bento_review::worktree_origin`); Tasks never lists them. Each opens its
// page here, or goes (its stack, its folder, its browser data) as a task does.

export interface ReviewWorktreesDeps {
  // The projects whose review worktrees are listed.
  projects: () => string[]
  openPage: (worktree: WorktreeInfo, label: string) => void
  openEnvironment: (worktree: WorktreeInfo, label: string) => void
  // Chooses the worktree's project and branch for review, as typing the
  // branch into the picker does, so ★ can review it.
  pick: (project: string, branch: string) => void
}

export interface ReviewWorktrees {
  element: HTMLElement
  refresh: () => Promise<void>
  dispose: () => void
}

interface Listed { project: string, worktree: WorktreeInfo }

/// Every project Bento knows (the ones Tasks and the terminal list), and the
/// one open here if it is not among them.
export function reviewProjects(current: string): string[] {
  const known = taskRepos()
  // The store may not have answered (no daemon yet): only the open one then.
  const projects = Array.isArray(known) ? [...known] : []
  if (current && !projects.includes(current)) projects.push(current)
  return projects
}

export function buildReviewWorktrees(deps: ReviewWorktreesDeps): ReviewWorktrees {
  const element = document.createElement('div')
  element.className = 'review-worktrees'
  const title = Object.assign(document.createElement('div'), { className: 'review-worktrees-title', textContent: reviewT('reviewWorktrees') })
  const list = document.createElement('div')
  list.className = 'review-worktrees-list'
  element.append(title, list)
  let refreshing = false

  const remove = async ({ project, worktree }: Listed): Promise<void> => {
    const label = worktree.branch ?? folderName(worktree.path)
    const ok = await askConfirm(reviewT('deleteReviewWorktreeConfirm', { name: label }), { title: reviewT('reviewWorktrees'), kind: 'warning' })
    if (!ok) return
    try {
      await invoke('task_delete', { repo: project, path: worktree.path, force: false })
    } catch (error) {
      const force = await askConfirm(reviewT('deleteReviewWorktreeForce', { error: String(error) }), { title: reviewT('reviewWorktrees'), kind: 'warning' })
      if (!force) return
      await invoke('task_delete', { repo: project, path: worktree.path, force: true }).catch(() => {})
    }
    announceWorktreeRemoved(worktree.path)
    await refresh()
  }

  const row = (listed: Listed): HTMLElement => {
    const { worktree } = listed
    const label = worktree.branch ?? folderName(worktree.path)
    const item = document.createElement('div')
    item.className = 'review-worktree'
    const text = document.createElement('div')
    text.className = 'review-worktree-text'
    text.append(
      Object.assign(document.createElement('span'), { className: 'review-worktree-branch', textContent: label }),
      Object.assign(document.createElement('span'), { className: 'review-worktree-folder', textContent: folderName(worktree.path) }),
    )
    item.title = worktree.path
    const branch = worktree.branch
    if (branch) text.addEventListener('click', () => deps.pick(listed.project, branch))
    item.append(
      text,
      rowAction('docker', reviewT('openEnvironment'), () => deps.openEnvironment(worktree, label)),
      rowAction('globe', reviewT('openPage'), () => deps.openPage(worktree, label)),
      rowAction('trash', reviewT('deleteReviewWorktree'), () => { void remove(listed) }),
    )
    return item
  }

  async function refresh(): Promise<void> {
    if (refreshing) return
    refreshing = true
    await loadTaskRepos().catch(() => {})
    const found: Listed[] = []
    for (const project of deps.projects()) {
      const worktrees = await invoke<WorktreeInfo[]>('git_review_worktrees', { repo: project }).catch(() => [] as WorktreeInfo[])
      for (const worktree of worktrees) found.push({ project, worktree })
    }
    refreshing = false
    element.hidden = found.length === 0
    const rows: HTMLElement[] = []
    for (const listed of found) rows.push(row(listed))
    list.replaceChildren(...rows)
  }

  // A task handed over from Tasks: its branch picked, in its own worktree.
  const stopListening = onReviewRequest(({ project, branch }) => deps.pick(project, branch))

  element.hidden = true
  return { element, refresh, dispose: stopListening }
}
