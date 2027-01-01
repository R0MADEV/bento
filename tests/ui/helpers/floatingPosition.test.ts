import { describe, expect, it } from 'vitest'
import { clampToViewport, snapToSide } from '../../../src/ui/helpers/floatingPosition'

const viewport = { width: 1000, height: 800 }

describe('clampToViewport', () => {
  it('leaves a position that already fits', () => {
    expect(clampToViewport({ x: 100, y: 100 }, { width: 460, height: 320 }, viewport)).toEqual({ x: 100, y: 100 })
  })

  it('pulls back a window dragged past the right edge', () => {
    expect(clampToViewport({ x: 9000, y: 0 }, { width: 460, height: 320 }, viewport).x).toBe(1000 - 460 - 16)
  })

  it('keeps a sliver on screen when dragged off the left', () => {
    // -16 and not 0: peeking out a little is allowed, but never losing it entirely.
    expect(clampToViewport({ x: -9000, y: 0 }, { width: 460, height: 320 }, viewport).x).toBe(-16)
  })

  it('clamps vertically against the viewport too', () => {
    expect(clampToViewport({ x: 0, y: 9000 }, { width: 460, height: 320 }, viewport).y).toBe(800 - 320 - 32)
  })

  it('still returns something usable when the window is taller than the viewport', () => {
    // With a window taller than the screen the bottom bound is negative:
    // the minimum has to win over the maximum, not the other way round, or it
    // would go off-screen.
    const pos = clampToViewport({ x: 0, y: 0 }, { width: 460, height: 900 }, viewport)
    expect(pos.y).toBeLessThanOrEqual(16)
  })
})

describe('snapToSide', () => {
  const button = { width: 44, height: 44 }

  it('sends a button dropped on the left half back to the left edge', () => {
    expect(snapToSide({ x: 300, y: 50 }, button, viewport)).toEqual({ x: 0, y: 50 })
  })

  it('sends a button dropped on the right half to the right edge, with the same margin', () => {
    // x is measured from the 16px the widget starts at, so the right edge
    // leaves 16px too: 1000 - 44 - 16 - 16.
    expect(snapToSide({ x: 700, y: 50 }, button, viewport)).toEqual({ x: 924, y: 50 })
  })
})
