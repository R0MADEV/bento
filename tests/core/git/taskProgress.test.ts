import { describe, it, expect, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => ({ clean: 0, synced: 0, total: 0 })) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { taskProgress } from '../../../src/core/git/taskProgress'

// The counting (clean = no changes, synced = not behind its base) is
// `bento_review::task_badges::task_progress`, shared with the CLI.
describe('taskProgress', () => {
  it('sends each worktree\'s changes and commits behind, and reads back the bars', async () => {
    mocks.invoke.mockResolvedValue({ clean: 2, synced: 2, total: 3 })
    const wts = [{ path: '/a' }, { path: '/b' }, { path: '/c' }]
    const changes = new Map([['/a', 0], ['/b', 5], ['/c', 0]])
    const ab = new Map([['/a', { ahead: 0, behind: 0 }], ['/b', { ahead: 1, behind: 2 }], ['/c', { ahead: 3, behind: 0 }]])
    expect(await taskProgress(wts, changes, ab)).toEqual({ clean: { done: 2, total: 3 }, synced: { done: 2, total: 3 } })
    expect(mocks.invoke).toHaveBeenCalledWith('task_progress', { tasks: [[0, 0], [5, 2], [0, 0]] })
  })

  it('sends what is not loaded yet as nothing pending, so the bars do not flash red', async () => {
    mocks.invoke.mockResolvedValue({ clean: 1, synced: 1, total: 1 })
    await taskProgress([{ path: '/a' }], new Map(), new Map())
    expect(mocks.invoke).toHaveBeenLastCalledWith('task_progress', { tasks: [[0, 0]] })
  })
})
