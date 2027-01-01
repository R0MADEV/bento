import { onTaskRequest, type TaskRequest } from '../../core/tasks/openRequests'
import { taskT } from './i18n'

// A branch sent back from Tech Review: its task's row selected, as a click
// on it does, to go on working in the same worktree. The list may still be
// loading (the panel just opened): it is waited for a while.

const WAIT_MS = 10_000

function rowOf(root: HTMLElement, branch: string): HTMLElement | null {
  for (const row of Array.from(root.querySelectorAll<HTMLElement>('.tasks-row'))) {
    if (row.dataset.branch === branch) return row
  }
  return null
}

function reveal(row: HTMLElement): void {
  row.scrollIntoView?.({ block: 'nearest' })
  row.click()
}

export function listenForReturnedTasks(root: HTMLElement, tell: (text: string) => void): () => void {
  const waiting: (() => void)[] = []

  const select = ({ branch }: TaskRequest): void => {
    const found = rowOf(root, branch)
    if (found) { reveal(found); return }
    const observer = new MutationObserver(() => {
      const late = rowOf(root, branch)
      if (!late) return
      done()
      reveal(late)
    })
    const timer = setTimeout(() => { done(); tell(taskT('noTaskForBranch', { branch })) }, WAIT_MS)
    const done = (): void => { observer.disconnect(); clearTimeout(timer) }
    waiting.push(done)
    observer.observe(root, { childList: true, subtree: true })
  }

  const stopListening = onTaskRequest(select)
  return () => {
    stopListening()
    for (const done of waiting) done()
  }
}
