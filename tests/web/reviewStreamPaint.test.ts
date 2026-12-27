// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'

const source = readFileSync('daemon/bento-daemon/src/remote/web/review.js', 'utf8')

interface ReviewClient {
  paintPinnedSoon: (element: HTMLElement, render: () => void) => void
}

function load(): ReviewClient {
  vi.stubGlobal('showChat', vi.fn())
  vi.stubGlobal('hideChat', vi.fn())
  vi.stubGlobal('esc', (text: string) => text)
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return globalThis as unknown as ReviewClient
}

// A review's answer streams in many chunks, and each one turned the whole
// text into HTML again: the longer the answer, the slower every chunk.
describe('painting a streamed answer on the phone', () => {
  it('paints the chunks of a frame once, with the latest text', () => {
    const queued: Array<() => void> = []
    vi.stubGlobal('requestAnimationFrame', (paint: () => void) => { queued.push(paint); return queued.length })
    const client = load()
    const element = document.createElement('div')
    const painted: string[] = []

    for (const text of ['a', 'ab', 'abc']) client.paintPinnedSoon(element, () => { painted.push(text) })
    expect(painted).toEqual([])
    expect(queued).toHaveLength(1)

    queued.shift()?.()
    expect(painted).toEqual(['abc'])

    client.paintPinnedSoon(element, () => { painted.push('abcd') })
    queued.shift()?.()
    expect(painted).toEqual(['abc', 'abcd'])
  })
})
