import { describe, expect, it } from 'vitest'
import { createFrameWatch, type SlowFrame } from '../../../src/core/perf/frameWatch'

// The desktop is measured, not guessed: each frame the window took longer
// than it should to draw is noted, with what was being painted around it.
describe('watching for slow frames', () => {
  const watch = (slow: SlowFrame[]) => createFrameWatch({ slowAfterMs: 50, onSlow: frame => slow.push(frame) })

  it('notes a frame that took longer than the limit, with how long', () => {
    const slow: SlowFrame[] = []
    const frames = watch(slow)
    frames.frame(0, true)
    frames.frame(16, true)
    frames.frame(130, true)
    expect(slow).toEqual([{ at: 130, gapMs: 114, outputChars: 0 }])
  })

  it('says how much terminal output was painted just before it', () => {
    const slow: SlowFrame[] = []
    const frames = watch(slow)
    frames.frame(0, true)
    frames.output(40_000)
    frames.output(2_000)
    frames.frame(90, true)
    frames.frame(106, true)
    frames.frame(200, true)
    expect(slow.map(frame => frame.outputChars)).toEqual([42_000, 0])
  })

  // A window behind others or minimized draws no frames at all: that is the
  // system resting, not a stutter.
  it('ignores the gap of a window that was not on screen', () => {
    const slow: SlowFrame[] = []
    const frames = watch(slow)
    frames.frame(0, true)
    frames.frame(5_000, false)
    frames.frame(5_016, true)
    frames.frame(9_000, true)
    expect(slow).toEqual([])
  })
})
