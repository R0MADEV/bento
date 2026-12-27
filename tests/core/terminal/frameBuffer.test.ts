import { afterEach, describe, expect, it, vi } from 'vitest'
import { createFrameBuffer } from '../../../src/core/terminal/frameBuffer'

const OPEN = '\x1b[?2026h'
const CLOSE = '\x1b[?2026l'

// A synchronized frame is held until it closes, with a cap so an open one
// never hides output for long. The cap restarted with every chunk, so a
// program that kept streaming inside an open frame painted nothing until the
// daemon paused it, and then everything landed at once.
describe('holding synchronized frames', () => {
  afterEach(() => { vi.useRealTimers() })

  it('paints complete frames at once', () => {
    const painted: string[] = []
    const buffer = createFrameBuffer(text => painted.push(text))
    buffer.feed(`a${OPEN}frame${CLOSE}`)
    expect(painted).toEqual([`a${OPEN}frame${CLOSE}`])
  })

  it('holds an open frame until it closes', () => {
    vi.useFakeTimers()
    const painted: string[] = []
    const buffer = createFrameBuffer(text => painted.push(text))
    buffer.feed(`${OPEN}half`)
    expect(painted).toEqual([])
    buffer.feed(`${CLOSE}`)
    expect(painted).toEqual([`${OPEN}half${CLOSE}`])
  })

  it('paints an open frame 150ms after it opened, even while more keeps coming', () => {
    vi.useFakeTimers()
    const painted: string[] = []
    const buffer = createFrameBuffer(text => painted.push(text))
    buffer.feed(`${OPEN}1`)
    for (let step = 0; step < 3; step += 1) {
      vi.advanceTimersByTime(60)
      buffer.feed(`${step}`)
    }
    expect(painted.join('')).toBe(`${OPEN}1012`)
  })

  it('starts the cap afresh for the next open frame', () => {
    vi.useFakeTimers()
    const painted: string[] = []
    const buffer = createFrameBuffer(text => painted.push(text))
    buffer.feed(`${OPEN}a`)
    vi.advanceTimersByTime(150)
    buffer.feed(`${OPEN}b`)
    vi.advanceTimersByTime(100)
    expect(painted).toEqual([`${OPEN}a`])
    vi.advanceTimersByTime(50)
    expect(painted).toEqual([`${OPEN}a`, `${OPEN}b`])
  })

  it('paints nothing after it is stopped', () => {
    vi.useFakeTimers()
    const painted: string[] = []
    const buffer = createFrameBuffer(text => painted.push(text))
    buffer.feed(`${OPEN}a`)
    buffer.stop()
    vi.advanceTimersByTime(500)
    expect(painted).toEqual([])
  })
})
