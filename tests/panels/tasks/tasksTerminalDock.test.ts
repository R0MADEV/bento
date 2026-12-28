// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import type { TaskHub } from '../../../src/panels/agents/taskHubs'

const mocks = vi.hoisted(() => ({
  hubs: new Map<string, unknown>(),
  acquire: vi.fn(),
  release: vi.fn(),
  end: vi.fn(),
}))
vi.mock('../../../src/panels/agents/taskHubs', () => ({
  acquireTaskHub: mocks.acquire,
  releaseTaskHub: mocks.release,
  endTaskHub: mocks.end,
}))

import { createTerminalDock, releaseWorktreeHubs } from '../../../src/panels/tasks/tasksTerminalDock'
import type { TasksPanelCtx } from '../../../src/panels/tasks/tasksPanelContext'
import type { Worktree } from '../../../src/core/git/worktree'

function fakeHub(): TaskHub {
  return { element: document.createElement('div'), fit: vi.fn(), persist: vi.fn(), dispose: vi.fn(), kill: vi.fn(), setActive: vi.fn(), show: vi.fn(async () => {}) }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  vi.stubGlobal('requestAnimationFrame', (fn: () => void) => { fn(); return 0 })
  mocks.acquire.mockReset()
  mocks.release.mockReset()
  mocks.end.mockReset()
  mocks.acquire.mockImplementation(async (path: string) => {
    if (!mocks.hubs.has(path)) mocks.hubs.set(path, fakeHub())
    return mocks.hubs.get(path)
  })
})

function mountedDock() {
  const ctx = { worktreeTerminals: new Map() } as unknown as TasksPanelCtx
  createTerminalDock(ctx, 'p1', document.createElement('div'))
  return ctx
}

const wt = (path: string) => ({ path }) as Worktree

describe("the Tasks panel's hold on the tasks' hubs", () => {
  it('holds each task\'s hub once, however often it is shown', async () => {
    const ctx = mountedDock()
    ctx.revealTerminal(wt('/t/a'))
    await vi.waitFor(() => expect(ctx.worktreeTerminals.has('/t/a')).toBe(true))
    ctx.showTerminal(wt('/t/a'))
    await Promise.resolve()
    expect(mocks.acquire).toHaveBeenCalledTimes(1)
  })

  it('lets every hub it holds go when the panel closes', async () => {
    const ctx = mountedDock()
    ctx.revealTerminal(wt('/t/a'))
    await vi.waitFor(() => expect(ctx.worktreeTerminals.has('/t/a')).toBe(true))
    const hub = ctx.worktreeTerminals.get('/t/a')
    releaseWorktreeHubs(ctx)
    expect(mocks.release).toHaveBeenCalledWith('/t/a', hub)
    expect(ctx.worktreeTerminals.size).toBe(0)
  })

  it('ends the agents of a task gone, for every panel', async () => {
    const ctx = mountedDock()
    ctx.revealTerminal(wt('/t/a'))
    await vi.waitFor(() => expect(ctx.worktreeTerminals.has('/t/a')).toBe(true))
    ctx.forgetTerminal('/t/a')
    expect(mocks.end).toHaveBeenCalledWith('/t/a')
    expect(ctx.worktreeTerminals.has('/t/a')).toBe(false)
  })
})
