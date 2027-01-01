// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { buildBackToTasks } from '../../../src/panels/review/reviewHandoff'
import { onTaskRequest } from '../../../src/core/tasks/openRequests'

// A review that does not pass sends the branch back to its task, to go on
// in the same worktree: nothing is moved or deleted.
describe('back to Tasks', () => {
  it('sends the branch under review back to its task', () => {
    const got = vi.fn()
    const stop = onTaskRequest(got)
    const button = buildBackToTasks({ getRepoPath: () => '/r/aps', getSelectedBranch: () => 'feat/login', tell: vi.fn() })
    button.click()
    expect(got).toHaveBeenCalledWith({ project: '/r/aps', branch: 'feat/login' })
    stop()
  })

  it('says to pick a branch first when none is', () => {
    const got = vi.fn()
    const stop = onTaskRequest(got)
    const tell = vi.fn()
    buildBackToTasks({ getRepoPath: () => '/r/aps', getSelectedBranch: () => null, tell }).click()
    expect(got).not.toHaveBeenCalled()
    expect(tell).toHaveBeenCalled()
    stop()
  })
})
