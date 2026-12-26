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

import { AGENTS_SLOT, followTaskAgents } from '../../../src/panels/tasks/taskAgents'

function listWithOneTask(): HTMLElement {
  const list = document.createElement('div')
  list.innerHTML = `<div class="${AGENTS_SLOT}" data-path="/r/task"></div>`
  return list
}

// The rows' agents change when a terminal's activity does, which the daemon
// tells (`terminal-activity`): they are asked again then, not every few seconds.
describe('following the agents of the tasks on screen', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    invoke.mockReset()
    invoke.mockResolvedValue({ '/r/task': [{ id: 'pty-1', agent: 'claude', tone: 'working' }] })
    handlers.clear()
  })
  afterEach(() => vi.useRealTimers())

  const asked = (): number => invoke.mock.calls.filter(([command]) => command === 'task_agents').length

  it('asks once on start, then again when activity is told, once for a burst', async () => {
    const stop = followTaskAgents(listWithOneTask())
    await vi.advanceTimersByTimeAsync(0)
    expect(asked()).toBe(1)

    for (let index = 0; index < 5; index += 1) handlers.get('terminal-activity')?.({ payload: { pty_id: 'pty-1' } })
    await vi.advanceTimersByTimeAsync(1_000)
    expect(asked()).toBe(2)

    await vi.advanceTimersByTimeAsync(10_000)
    expect(asked()).toBe(2)
    stop()
  })

  it('stops asking and listening when stopped', async () => {
    const stop = followTaskAgents(listWithOneTask())
    await vi.advanceTimersByTimeAsync(0)
    stop()
    invoke.mockClear()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(invoke).not.toHaveBeenCalled()
    expect(handlers.has('terminal-activity')).toBe(false)
  })
})
