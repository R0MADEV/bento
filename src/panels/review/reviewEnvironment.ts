import type { Worktree } from '../../core/git/worktree'
import type { DetailLifecycle } from '../docker/containerDetail'
import { createTaskDockerView } from '../tasks/TaskDockerView'
import { reviewPageHead } from './reviewPageHead'

// A review worktree's environment, where its diff is: the very view Tasks
// shows for a task (its stack, start and stop, logs, why a service stopped),
// so compose, devcontainer and local projects behave as they do there. What
// the environment is stays the core's (`bento_docker::environment`).

export interface ReviewEnvironment {
  open: (worktree: Worktree, label: string) => Promise<void>
  close: () => void
}

const SHOWING = 'review-detail--page'
const NO_LIFECYCLE: DetailLifecycle = { pause: () => {}, resume: () => {}, dispose: () => {} }

export function buildReviewEnvironment(detail: HTMLElement): ReviewEnvironment {
  const wrap = document.createElement('div')
  wrap.className = 'review-page review-environment'
  const body = document.createElement('div')
  body.className = 'review-environment-body'
  const { head, label } = reviewPageHead(() => close())
  wrap.append(head, body)

  let lifecycle = NO_LIFECYCLE
  const resetDetail = (): void => {
    lifecycle.dispose()
    lifecycle = NO_LIFECYCLE
  }
  const view = createTaskDockerView({
    showDetail: (...nodes) => body.replaceChildren(...nodes),
    resetDetail,
    setLifecycle: next => { lifecycle = next },
  })

  const close = (): void => {
    if (!wrap.isConnected) return
    resetDetail()
    wrap.remove()
    detail.classList.remove(SHOWING)
  }

  const open = async (worktree: Worktree, name: string): Promise<void> => {
    close()
    label.textContent = name
    body.replaceChildren()
    detail.classList.add(SHOWING)
    detail.append(wrap)
    // A prepared devcontainer shows its addresses; any other project its stack
    // (or that it has none), exactly as Tasks decides.
    const isDevcontainer = await view.showDevcontainerUrls(worktree, undefined, () => wrap.isConnected)
    if (isDevcontainer || !wrap.isConnected) return
    await view.isolate(worktree)
  }

  return { open, close }
}
