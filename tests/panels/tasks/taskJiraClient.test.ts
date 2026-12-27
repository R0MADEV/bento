import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { fetchTaskIssue, forgetTaskIssues } from '../../../src/panels/tasks/taskJiraClient'

// Every reload of the Tasks list (after a commit, a delete, a rebase) asked
// Jira again for every branch.
describe('the issue a task branch names', () => {
  beforeEach(() => { invokeMock.mockReset(); forgetTaskIssues() })
  afterEach(() => { vi.useRealTimers() })

  it('is asked once a minute per branch', async () => {
    vi.useFakeTimers()
    invokeMock.mockResolvedValue({ key: 'KAN-1' })
    await fetchTaskIssue('task/a')
    await fetchTaskIssue('task/a')
    expect(invokeMock).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(61_000)
    await fetchTaskIssue('task/a')
    expect(invokeMock).toHaveBeenCalledTimes(2)
  })

  it('asks again after a lookup that failed', async () => {
    invokeMock.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(null)
    expect(await fetchTaskIssue('task/b')).toBeNull()
    await fetchTaskIssue('task/b')
    expect(invokeMock).toHaveBeenCalledTimes(2)
  })

  it('shares one lookup between callers asking at the same time', async () => {
    invokeMock.mockResolvedValue(null)
    await Promise.all([fetchTaskIssue('task/c'), fetchTaskIssue('task/c')])
    expect(invokeMock).toHaveBeenCalledTimes(1)
  })
})
