// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'

const SOURCE = readFileSync('daemon/bento-daemon/src/remote/web/terminal.js', 'utf8')
const FRAMES = readFileSync('daemon/bento-daemon/src/remote/web/frames.js', 'utf8')

class FakeSocket {
  static made: FakeSocket[] = []
  onopen: (() => void) | null = null
  onmessage: ((event: { data: unknown }) => void) | null = null
  onclose: (() => void) | null = null
  constructor(public url: string) { FakeSocket.made.push(this) }
  send(): void {}
  close(): void {}
}

interface Client {
  q: string
  ws: unknown
  leaving: boolean
  connect: (id: string) => void
  enableTouchScroll: (element: HTMLElement) => void
  goBack: () => void
  backToReview: boolean
}

function load(): Client {
  document.body.innerHTML = '<input id="inp"><div id="list"></div><span id="dot"></span><span id="ttitle"></span>'
  vi.stubGlobal('esc', (text: string) => String(text))
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve([]) } as Response)))
  vi.stubGlobal('WebSocket', FakeSocket)
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  ;(0, eval)(FRAMES.replace(/^(let|const) /gm, 'var '))
  ;(0, eval)(SOURCE.replace(/^(let|const) /gm, 'var '))
  return client
}

describe('the phone terminal socket', () => {
  afterEach(() => {
    vi.useRealTimers()
    FakeSocket.made = []
  })

  // Going back and opening another terminal quickly: the old socket's late
  // close reconnected to the old terminal and took the new one's place.
  it('a socket that is no longer the current one is ignored when it closes', () => {
    vi.useFakeTimers()
    const client = load()
    client.leaving = false
    client.connect('pty-old')
    const old = FakeSocket.made[0]
    client.connect('pty-new')
    const current = client.ws

    old.onclose?.()
    vi.advanceTimersByTime(20_000)

    expect(client.ws).toBe(current)
    expect(FakeSocket.made).toHaveLength(2)
  })

  // A review's report sits above its terminal: leaving the terminal stops
  // following it, or it would keep painting over the next terminal opened.
  it('leaving the terminal leaves the review report above it', () => {
    const client = load()
    document.body.innerHTML += '<div id="view"></div><div id="tabbar"></div>'
    const leaveReviewReport = vi.fn()
    vi.stubGlobal('leaveReviewReport', leaveReviewReport)
    vi.stubGlobal('switchTab', vi.fn())
    client.backToReview = true
    client.goBack()
    expect(leaveReviewReport).toHaveBeenCalled()
  })

  // Each terminal opened added four more touch listeners to the same box,
  // so one finger scrolled many times over.
  it('installs the touch scrolling once on its box', () => {
    const client = load()
    const box = document.createElement('div')
    const added = vi.spyOn(box, 'addEventListener')
    client.enableTouchScroll(box)
    client.enableTouchScroll(box)
    expect(added.mock.calls.filter(([type]) => type === 'touchmove')).toHaveLength(1)
  })
})

// The phone has no Cmd + / −: the terminal's A− / A+ changes xterm's own
// font size (a CSS zoom would break its touch and cursor maths) and refits.
describe('the phone terminal text size', () => {
  afterEach(() => { localStorage.clear() })

  // The scale itself is text-size.js's (`textScaleOf`): here only xterm's size of it.
  it("turns a section's scale into xterm's font size", () => {
    const client = load() as unknown as { terminalFontSize: (scale: number) => number }
    expect(client.terminalFontSize(1.5)).toBe(19.5)
    expect(client.terminalFontSize(1)).toBe(13)
  })

  it('an A+ on the terminal section sets xterm font size and refits', () => {
    const client = load() as unknown as { term: { options: { fontSize: number } }, fit: { fit: () => void } }
    const fitted = vi.fn()
    client.term = { options: { fontSize: 13 } }
    client.fit = { fit: fitted }

    window.dispatchEvent(new CustomEvent('bento:text-scale', { detail: { key: 'review.runs', scale: 2 } }))
    expect(client.term.options.fontSize).toBe(13)

    window.dispatchEvent(new CustomEvent('bento:text-scale', { detail: { key: 'terminal', scale: 1.2 } }))
    expect(client.term.options.fontSize).toBeCloseTo(15.6)
    expect(fitted).toHaveBeenCalled()
  })
})
