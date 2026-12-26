// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke, listen, handlers } = vi.hoisted(() => {
  const handlers = new Map<string, (event: { payload: unknown }) => void>()
  const listen = vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler)
    return () => { handlers.delete(name) }
  })
  return { invoke: vi.fn(), listen, handlers }
})
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({ listen }))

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
    handlers.clear()
  })
  afterEach(() => vi.useRealTimers())

  const asked = (): number => invoke.mock.calls.filter(([command]) => command === 'pty_list').length

  it('hands each terminal what the daemon says of it, asking once for all of them', async () => {
    invoke.mockResolvedValue([
      { id: 'pty-1', title: '', cwd: '', scope: null, activity: 'working', attention: null },
      { id: 'pty-2', title: '', cwd: '', scope: null, activity: 'waiting', attention: 'bell' },
    ])
    const first = vi.fn()
    const second = vi.fn()
    const stopFirst = followActivity('pty-1', first)
    const stopSecond = followActivity('pty-2', second)

    await vi.advanceTimersByTimeAsync(0)

    expect(first).toHaveBeenCalledWith({ activity: 'working', attention: null })
    expect(second).toHaveBeenCalledWith({ activity: 'waiting', attention: 'bell' })
    expect(asked()).toBe(1)
    stopFirst()
    stopSecond()
  })

  // The daemon tells each change (`activity.subscribe`): nothing is asked for it.
  it('passes on a change the daemon tells, without asking', async () => {
    invoke.mockResolvedValue([])
    const follow = vi.fn()
    const stop = followActivity('pty-1', follow)
    await vi.advanceTimersByTimeAsync(0)

    handlers.get('terminal-activity')?.({ payload: { pty_id: 'pty-1', activity: 'waiting', attention: 'waiting' } })
    handlers.get('terminal-activity')?.({ payload: { pty_id: 'pty-9', activity: 'working', attention: null } })

    expect(follow).toHaveBeenCalledWith({ activity: 'waiting', attention: 'waiting' })
    expect(follow).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(10_000)
    expect(asked()).toBe(1)
    stop()
  })

  // A change told while reconnecting to the daemon would be lost otherwise.
  it('still asks now and then, in case a change was missed', async () => {
    invoke.mockResolvedValue([])
    const stop = followActivity('pty-1', vi.fn())
    await vi.advanceTimersByTimeAsync(30_000)
    expect(asked()).toBe(2)
    stop()
  })

  it('stops asking and listening when nobody follows any more', async () => {
    invoke.mockResolvedValue([])
    const stop = followActivity('pty-1', vi.fn())
    await vi.advanceTimersByTimeAsync(0)
    stop()
    invoke.mockClear()

    await vi.advanceTimersByTimeAsync(60_000)

    expect(invoke).not.toHaveBeenCalled()
    expect(handlers.has('terminal-activity')).toBe(false)
  })
})
