// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { acquireTaskHub, endTaskHub, releaseTaskHub, type TaskHub } from '../../../src/panels/agents/taskHubs'

function fakeHub(): TaskHub {
  return { element: document.createElement('div'), fit: vi.fn(), persist: vi.fn(), dispose: vi.fn(), kill: vi.fn(), setActive: vi.fn(), show: vi.fn(async () => {}) }
}

describe('the hubs of the tasks, one per task for every panel', () => {
  it('gives the same hub to whoever asks for a task, even at once', async () => {
    const create = vi.fn(() => fakeHub())
    const [one, two] = await Promise.all([acquireTaskHub('/t/a', create), acquireTaskHub('/t/a', create)])
    expect(one).toBe(two)
    expect(create).toHaveBeenCalledTimes(1)
    endTaskHub('/t/a')
  })

  it('is disposed once the last panel holding it lets it go, and made anew next time', async () => {
    const create = vi.fn(() => fakeHub())
    const hub = await acquireTaskHub('/t/b', create)
    await acquireTaskHub('/t/b', create)
    releaseTaskHub('/t/b', hub)
    expect(hub.dispose).not.toHaveBeenCalled()
    releaseTaskHub('/t/b', hub)
    expect(hub.dispose).toHaveBeenCalledTimes(1)
    const again = await acquireTaskHub('/t/b', create)
    expect(again).not.toBe(hub)
    releaseTaskHub('/t/b', again)
  })

  it('a task gone ends its agents for everyone; a late release leaves the next hub alone', async () => {
    const create = vi.fn(() => fakeHub())
    const old = await acquireTaskHub('/t/c', create)
    endTaskHub('/t/c')
    expect(old.kill).toHaveBeenCalledTimes(1)
    const next = await acquireTaskHub('/t/c', create)
    releaseTaskHub('/t/c', old)
    expect(next.dispose).not.toHaveBeenCalled()
    expect(old.dispose).not.toHaveBeenCalled()
    releaseTaskHub('/t/c', next)
    expect(next.dispose).toHaveBeenCalledTimes(1)
  })
})
