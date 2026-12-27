// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(async () => true) }))

import { buildResetView } from '../../../src/panels/tasks/ResetView'

// A finished action waited a fixed 900ms or 1.2s before the task list and its
// changes were read again: the result was there, the screen just held it back.
describe('a task action that finished', () => {
  afterEach(() => { vi.useRealTimers() })

  it('reloads at once after a reset, with no fixed wait', async () => {
    vi.useFakeTimers()
    invokeMock.mockResolvedValue(undefined)
    const onComplete = vi.fn()
    const view = buildResetView({
      worktree: { path: '/repo', branch: 'main', head: 'abc', bare: false },
      baseBranch: 'main',
      buildSubHead: () => document.createElement('div'),
      onBack: () => {},
      onComplete,
      recordOperation: () => {},
    })
    document.body.append(view)
    view.querySelector<HTMLButtonElement>('.tasks-commit-btn')!.click()
    await vi.advanceTimersByTimeAsync(0)
    expect(onComplete).toHaveBeenCalledTimes(1)
  })
})
