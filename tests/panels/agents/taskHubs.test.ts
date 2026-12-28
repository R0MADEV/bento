// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { forgetTaskHub, hubForTask, taskHubs, type TaskHub } from '../../../src/panels/agents/taskHubs'

function fakeHub(): TaskHub {
  return { element: document.createElement('div'), fit: vi.fn(), persist: vi.fn(), dispose: vi.fn(), kill: vi.fn(), setActive: vi.fn(), show: vi.fn(async () => {}) }
}

describe('the hubs of the tasks, one per task for every panel', () => {
  it('gives the same hub to whoever asks for a task, even at once', async () => {
    const create = vi.fn(() => fakeHub())
    const [one, two] = await Promise.all([hubForTask('/t/a', create), hubForTask('/t/a', create)])
    expect(one).toBe(two)
    expect(create).toHaveBeenCalledTimes(1)
    expect(taskHubs().get('/t/a')).toBe(one)
    forgetTaskHub('/t/a')
  })

  it('a task forgotten gets a new hub next time', async () => {
    const create = vi.fn(() => fakeHub())
    const first = await hubForTask('/t/b', create)
    forgetTaskHub('/t/b')
    const second = await hubForTask('/t/b', create)
    expect(second).not.toBe(first)
    forgetTaskHub('/t/b')
  })
})
