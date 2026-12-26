// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { everyWhileVisible } from '../../src/ui/helpers/everyWhileVisible'

const setHidden = (hidden: boolean): void => {
  Object.defineProperty(document, 'hidden', { configurable: true, value: hidden })
  document.dispatchEvent(new Event('visibilitychange'))
}

describe('everyWhileVisible', () => {
  afterEach(() => {
    vi.useRealTimers()
    setHidden(false)
  })

  it('repeats the task while the page is on screen', () => {
    vi.useFakeTimers()
    const task = vi.fn()
    const stop = everyWhileVisible(task, 1000)
    vi.advanceTimersByTime(3000)
    expect(task).toHaveBeenCalledTimes(3)
    stop()
  })

  // Minimised or covered by another app, nothing it paints can be seen.
  it('does not run while the page is hidden, and runs as soon as it shows again', () => {
    vi.useFakeTimers()
    const task = vi.fn()
    const stop = everyWhileVisible(task, 1000)
    setHidden(true)
    vi.advanceTimersByTime(5000)
    expect(task).not.toHaveBeenCalled()
    expect(vi.getTimerCount()).toBe(0)
    setHidden(false)
    expect(task).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(1000)
    expect(task).toHaveBeenCalledTimes(2)
    stop()
  })

  it('stops for good when asked', () => {
    vi.useFakeTimers()
    const task = vi.fn()
    const stop = everyWhileVisible(task, 1000)
    stop()
    setHidden(true)
    setHidden(false)
    vi.advanceTimersByTime(3000)
    expect(task).not.toHaveBeenCalled()
    expect(vi.getTimerCount()).toBe(0)
  })
})
