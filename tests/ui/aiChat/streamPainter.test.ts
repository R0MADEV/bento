// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createStreamPainter } from '../../../src/ui/aiChat/streamPainter'

// An answer comes in thousands of chunks: repainting the whole thread and
// saving the whole history on each one froze the window and queued
// megabytes of writes.
describe('painting an answer as it streams', () => {
  afterEach(() => vi.useRealTimers())

  it('repaints once a frame and saves once it pauses, whatever the chunks', async () => {
    vi.useFakeTimers()
    const render = vi.fn()
    const persist = vi.fn()
    const show = createStreamPainter(render, persist)
    const answer = { role: 'assistant' as const, content: '' }

    for (let index = 0; index < 500; index += 1) show(answer, `chunk ${index}`)
    expect(answer.content).toBe('chunk 499')

    await vi.advanceTimersByTimeAsync(20)
    expect(render).toHaveBeenCalledTimes(1)
    expect(persist).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(1_000)
    expect(persist).toHaveBeenCalledTimes(1)
  })
})
