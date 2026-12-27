import { afterEach, describe, expect, it, vi } from 'vitest'
import { trailing } from '../../../src/ui/helpers/trailing'

// Dragging a splitter resizes a terminal on every pointer move, and each new
// size makes the agent inside repaint its whole screen: only the size it ends
// at is asked for.
describe('a call that waits for the calls to stop', () => {
  afterEach(() => { vi.useRealTimers() })

  it('runs once, with the last arguments, after the calls pause', () => {
    vi.useFakeTimers()
    const run = vi.fn()
    const resize = trailing(run, 80)
    for (let cols = 80; cols < 90; cols += 1) {
      resize.call(cols)
      vi.advanceTimersByTime(20)
    }
    expect(run).not.toHaveBeenCalled()
    vi.advanceTimersByTime(80)
    expect(run).toHaveBeenCalledTimes(1)
    expect(run).toHaveBeenCalledWith(89)
  })

  it('runs nothing once cancelled', () => {
    vi.useFakeTimers()
    const run = vi.fn()
    const resize = trailing(run, 80)
    resize.call(1)
    resize.cancel()
    vi.advanceTimersByTime(200)
    expect(run).not.toHaveBeenCalled()
  })
})
