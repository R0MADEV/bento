import { describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => 'task:/r/wt') }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { scopeOfTask, shouldAdoptTerminal, slotsToDrop } from '../../../src/panels/agents/terminalAdoption'

describe('shouldAdoptTerminal', () => {
  const known = new Set(['pty-agent-mine'])
  const main = { adoptsGeneral: true, scope: null }
  const worktreeHub = { adoptsGeneral: false, scope: 'task:/r/wt' }
  const general = (id: string) => ({ id, scope: null })

  it('adopts a shell opened from the phone', () => {
    expect(shouldAdoptTerminal(general('pty-mobile-3'), known, main)).toBe(true)
  })

  it('adopts a terminal opened from the CLI', () => {
    expect(shouldAdoptTerminal(general('pty-7'), known, main)).toBe(true)
  })

  it('skips a terminal the panel already tracks', () => {
    expect(shouldAdoptTerminal(general('pty-agent-mine'), known, main)).toBe(false)
  })

  it('skips an agent another desktop panel owns', () => {
    expect(shouldAdoptTerminal(general('pty-agent-other'), known, main)).toBe(false)
  })

  it('leaves a task terminal out of the main hub', () => {
    expect(shouldAdoptTerminal({ id: 'pty-7', scope: 'task:/r/wt' }, known, main)).toBe(false)
  })

  it('a worktree hub takes its task terminals, wherever they were opened', () => {
    expect(shouldAdoptTerminal({ id: 'pty-7', scope: 'task:/r/wt' }, known, worktreeHub)).toBe(true)
    expect(shouldAdoptTerminal({ id: 'pty-agent-x', scope: 'task:/r/wt' }, known, worktreeHub)).toBe(true)
  })

  it('a worktree hub takes nothing else', () => {
    expect(shouldAdoptTerminal({ id: 'pty-8', scope: 'task:/r/other' }, known, worktreeHub)).toBe(false)
    expect(shouldAdoptTerminal(general('pty-mobile-3'), known, worktreeHub)).toBe(false)
  })

  it('a hub that does not know its scope yet adopts nothing', () => {
    expect(shouldAdoptTerminal({ id: 'pty-7', scope: 'task:/r/wt' }, known, { adoptsGeneral: false, scope: null })).toBe(false)
  })
})

describe('scopeOfTask', () => {
  it('asks the daemon how it spells the task scope, once', async () => {
    const scope = scopeOfTask('/r/wt/')
    expect(scope()).toBeNull()
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(scope()).toBe('task:/r/wt')
    expect(mocks.invoke).toHaveBeenCalledWith('task_scope', { path: '/r/wt/' })
  })

  it('a panel with no task has no scope and asks nothing', () => {
    mocks.invoke.mockClear()
    expect(scopeOfTask()()).toBeNull()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
})

describe('slotsToDrop', () => {
  const listed = [{ id: 'pty-agent-live', scope: null }]

  // A phone's shell has no session to resume, and an exited agent is already
  // marked: once the daemon no longer has their terminal, they go.
  it('drops a phone terminal or an exited one whose terminal is gone, last first', () => {
    const slots = [
      { ptyId: 'pty-mobile-1' },
      { ptyId: 'pty-agent-live' },
      { ptyId: 'pty-agent-gone', exited: true },
    ]
    expect(slotsToDrop(slots, listed)).toEqual([2, 0])
  })

  it('keeps a desktop agent whose terminal is gone but has not exited: it can be resumed', () => {
    expect(slotsToDrop([{ ptyId: 'pty-agent-gone' }], listed)).toEqual([])
  })
})
