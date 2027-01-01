// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { listenForReturnedTasks } from '../../../src/panels/tasks/tasksHandoff'
import { requestTask } from '../../../src/core/tasks/openRequests'

function row(branch: string): HTMLElement {
  const el = Object.assign(document.createElement('div'), { className: 'tasks-row' })
  el.dataset.branch = branch
  el.dataset.path = `/r/aps.worktrees/${branch}`
  return el
}

describe('a task sent back from Tech Review', () => {
  beforeEach(() => { document.body.replaceChildren(); vi.useRealTimers() })

  it('selects the task of that branch', () => {
    const root = document.createElement('div')
    const mine = row('feat/login')
    root.append(row('feat/other'), mine)
    document.body.append(root)
    const clicked = vi.fn()
    mine.addEventListener('click', clicked)
    const stop = listenForReturnedTasks(root, vi.fn())
    requestTask({ project: '/r/aps', branch: 'feat/login' })
    expect(clicked).toHaveBeenCalled()
    stop()
  })

  it('waits for the list when it is still loading', async () => {
    const root = document.createElement('div')
    document.body.append(root)
    const stop = listenForReturnedTasks(root, vi.fn())
    requestTask({ project: '/r/aps', branch: 'feat/late' })
    const late = row('feat/late')
    const clicked = vi.fn()
    late.addEventListener('click', clicked)
    root.append(late)
    await vi.waitFor(() => expect(clicked).toHaveBeenCalled())
    stop()
  })

  it('says so when the branch has no task', () => {
    vi.useFakeTimers()
    const root = document.createElement('div')
    document.body.append(root)
    const tell = vi.fn()
    const stop = listenForReturnedTasks(root, tell)
    requestTask({ project: '/r/aps', branch: 'feat/none' })
    vi.advanceTimersByTime(15_000)
    expect(tell).toHaveBeenCalled()
    stop()
  })
})
