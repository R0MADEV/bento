import { describe, it, expect } from 'vitest'
import { createBoundsSync, type Rect } from '../../../src/core/web/boundsSync'

const rect = (rectX: number, rectY: number, width = 100, height = 50): Rect => ({ rectX, rectY, width, height })

function harness(read: () => Rect) {
  const sent: Rect[] = []
  const frames: Array<() => void> = []
  const sync = createBoundsSync({ read, send: r => sent.push(r), schedule: cb => { frames.push(cb) } })
  const flush = () => { frames.splice(0).forEach(cb => cb()) }
  return { sync, sent, frames, flush }
}

describe('createBoundsSync', () => {
  it('sends at most one update per frame however many requests arrive', () => {
    let current = rect(0, 0)
    const h = harness(() => current)
    h.sync.request()
    current = rect(5, 0)
    h.sync.request()
    h.sync.request()
    expect(h.frames).toHaveLength(1)
    h.flush()
    expect(h.sent).toEqual([rect(5, 0)])
  })

  it('reads the rect when the frame runs, not when it was requested', () => {
    let current = rect(0, 0)
    const h = harness(() => current)
    h.sync.request()
    current = rect(9, 9, 300, 200)
    h.flush()
    expect(h.sent).toEqual([rect(9, 9, 300, 200)])
  })

  it('skips the update when the rect did not change since the last one sent', () => {
    const h = harness(() => rect(1, 2))
    h.sync.request()
    h.flush()
    h.sync.request()
    h.flush()
    expect(h.sent).toHaveLength(1)
  })

  it('sends a position-only move', () => {
    let current = rect(0, 0)
    const h = harness(() => current)
    h.sync.request()
    h.flush()
    current = rect(40, 0)
    h.sync.request()
    h.flush()
    expect(h.sent).toEqual([rect(0, 0), rect(40, 0)])
  })

  it('sends again after reset, when the native view was placed some other way', () => {
    const h = harness(() => rect(1, 2))
    h.sync.request()
    h.flush()
    h.sync.reset()
    h.sync.request()
    h.flush()
    expect(h.sent).toHaveLength(2)
  })

  it('ignores sub-pixel jitter', () => {
    let current = rect(10, 10)
    const h = harness(() => current)
    h.sync.request()
    h.flush()
    current = rect(10.2, 10.1, 100.3, 50)
    h.sync.request()
    h.flush()
    expect(h.sent).toHaveLength(1)
  })
})
