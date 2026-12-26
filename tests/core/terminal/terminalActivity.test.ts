// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { attentionOf, followActivity, statusOf } from '../../../src/core/terminal/terminalActivity'

// Whether a terminal works, waits or rests is the core's to say
// (`bento_core::activity`); the desktop only words it its own way.
describe('the activity the daemon reports', () => {
  it('is named as the desktop names its states', () => {
    expect(statusOf('working')).toBe('working')
    expect(statusOf('waiting')).toBe('blocked')
    expect(statusOf('idle')).toBe('idle')
    expect(attentionOf('bell')).toBe('bell')
    expect(attentionOf('waiting')).toBe('blocked')
    expect(attentionOf(null)).toBeUndefined()
  })
})

describe('followActivity', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    invoke.mockReset()
  })
  afterEach(() => vi.useRealTimers())

  it('hands each terminal what the daemon says of it, asking once for all of them', async () => {
    invoke.mockResolvedValue([
      { id: 'pty-1', title: '', cwd: '', scope: null, activity: 'working', attention: null },
      { id: 'pty-2', title: '', cwd: '', scope: null, activity: 'waiting', attention: 'bell' },
    ])
    const first = vi.fn()
    const second = vi.fn()
    const stopFirst = followActivity('pty-1', first)
    const stopSecond = followActivity('pty-2', second)

    await vi.advanceTimersByTimeAsync(2_000)

    expect(first).toHaveBeenCalledWith({ activity: 'working', attention: null })
    expect(second).toHaveBeenCalledWith({ activity: 'waiting', attention: 'bell' })
    expect(invoke.mock.calls.filter(([command]) => command === 'pty_list')).toHaveLength(1)
    stopFirst()
    stopSecond()
  })

  it('stops asking when nobody follows any more', async () => {
    invoke.mockResolvedValue([])
    const stop = followActivity('pty-1', vi.fn())
    stop()

    await vi.advanceTimersByTimeAsync(10_000)

    expect(invoke).not.toHaveBeenCalled()
  })
})
