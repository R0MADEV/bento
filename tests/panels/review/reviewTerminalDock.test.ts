// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { forgetTaskHub, type TaskHub } from '../../../src/panels/agents/taskHubs'
import { createReviewTerminalDock } from '../../../src/panels/review/reviewTerminalDock'

function fakeHub(name: string): TaskHub {
  const element = Object.assign(document.createElement('div'), { className: `hub-${name}` })
  return { element, fit: vi.fn(), persist: vi.fn(), dispose: vi.fn(), kill: vi.fn(), setActive: vi.fn(), show: vi.fn(async () => {}) }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
  forgetTaskHub('/r-a')
  forgetTaskHub('/r-b')
})

describe("the review panel's terminal dock", () => {
  it("opens on the task of the review and shows its agent's terminal", async () => {
    const hubs = new Map([['/r-a', fakeHub('a')], ['/r-b', fakeHub('b')]])
    const container = document.createElement('div')
    const dock = createReviewTerminalDock(container, path => hubs.get(path)!)
    container.append(dock.resizer, dock.element)
    await dock.show('/r-a', 'pty-review-1-0')
    expect(dock.element.classList.contains('collapsed')).toBe(false)
    expect(dock.element.querySelector('.hub-a')).not.toBeNull()
    expect(hubs.get('/r-a')!.show).toHaveBeenCalledWith('pty-review-1-0')
    expect(hubs.get('/r-a')!.setActive).toHaveBeenCalledWith(true)
  })

  it("another review's task takes the dock and the one before stops polling", async () => {
    const hubs = new Map([['/r-a', fakeHub('a')], ['/r-b', fakeHub('b')]])
    const container = document.createElement('div')
    const dock = createReviewTerminalDock(container, path => hubs.get(path)!)
    await dock.show('/r-a', 'pty-1')
    await dock.show('/r-b', 'pty-2')
    expect(dock.element.querySelector('.hub-a')).toBeNull()
    expect(dock.element.querySelector('.hub-b')).not.toBeNull()
    expect(hubs.get('/r-a')!.setActive).toHaveBeenLastCalledWith(false)
  })
})

describe('the report in the terminal dock', () => {
  it('goes above the terminal of the task', async () => {
    const hub = fakeHub('a')
    const container = document.createElement('div')
    const dock = createReviewTerminalDock(container, () => hub)
    container.append(dock.resizer, dock.element)
    dock.showReport({ content: '# Informe', meta: 'feat/x' })
    await dock.show('/r-a', null)
    const list = dock.element.querySelector('.tasks-term-dock')!
    expect(list.firstElementChild?.classList.contains('review-terminal-report')).toBe(true)
    expect(list.lastElementChild?.classList.contains('hub-a')).toBe(true)
  })
})
