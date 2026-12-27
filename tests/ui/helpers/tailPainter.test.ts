// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { createTailPainter } from '../../../src/ui/helpers/tailPainter'

function frames(): { schedule: (paint: () => void) => void; run: () => void; waiting: () => number } {
  let queued: Array<() => void> = []
  return {
    schedule: paint => { queued.push(paint) },
    run: () => { const now = queued; queued = []; for (const paint of now) paint() },
    waiting: () => queued.length,
  }
}

function scrollable(element: HTMLElement, height: number, viewport: number): void {
  Object.defineProperty(element, 'scrollHeight', { configurable: true, get: () => height })
  Object.defineProperty(element, 'clientHeight', { configurable: true, get: () => viewport })
}

// A review's progress came in many chunks, and each one read the whole text
// back from the DOM, rewrote it and forced a layout to scroll to the end.
describe('painting a streamed tail of text', () => {
  it('paints the chunks of a frame once, together', () => {
    const element = document.createElement('pre')
    const clock = frames()
    const append = createTailPainter(element, 100, clock.schedule)

    append('uno ')
    append('dos ')
    append('tres')
    expect(clock.waiting()).toBe(1)
    expect(element.textContent).toBe('')

    clock.run()
    expect(element.textContent).toBe('uno dos tres')
  })

  it('keeps only the last characters up to its cap', () => {
    const element = document.createElement('pre')
    const clock = frames()
    const append = createTailPainter(element, 5, clock.schedule)
    append('abcdefgh')
    clock.run()
    expect(element.textContent).toBe('defgh')
  })

  it('follows the end only while the reader is at the bottom', () => {
    const element = document.createElement('pre')
    const clock = frames()
    const append = createTailPainter(element, 1_000, clock.schedule)

    scrollable(element, 500, 100)
    element.scrollTop = 400
    append('a')
    scrollable(element, 900, 100)
    clock.run()
    expect(element.scrollTop).toBe(900)

    element.scrollTop = 50
    append('b')
    scrollable(element, 1_300, 100)
    clock.run()
    expect(element.scrollTop).toBe(50)
  })
})
