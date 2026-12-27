// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'

const FRAMES = readFileSync('daemon/bento-daemon/src/remote/web/frames.js', 'utf8')
const TERMINAL = readFileSync('daemon/bento-daemon/src/remote/web/terminal.js', 'utf8')
const OPEN = '\x1b[?2026h'
const CLOSE = '\x1b[?2026l'

class FakeSocket {
  static made: FakeSocket[] = []
  readyState = 1
  sent: string[] = []
  onopen: (() => void) | null = null
  onmessage: ((event: { data: unknown }) => void) | null = null
  onclose: (() => void) | null = null
  constructor(public url: string) { FakeSocket.made.push(this) }
  send(text: string): void { this.sent.push(text) }
  close(): void {}
}

interface Client {
  q: string
  ws: FakeSocket | null
  leaving: boolean
  term: { write: (text: string) => void; resize?: () => void; rows?: number; cols?: number } | null
  fit: { proposeDimensions: () => { rows: number; cols: number } } | null
  connect: (id: string) => void
  load: () => Promise<void>
  askResize: () => void
  makeFrameBuffer: (paint: (text: string) => void) => { feed: (text: string) => void; stop: () => void }
}

function load(): Client {
  document.body.innerHTML = '<input id="inp"><div id="list"></div><span id="dot"></span><span id="ttitle"></span>'
  vi.stubGlobal('esc', (text: string) => String(text))
  vi.stubGlobal('WebSocket', FakeSocket)
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  ;(0, eval)(FRAMES.replace(/^(let|const) /gm, 'var '))
  ;(0, eval)(TERMINAL.replace(/^(let|const) /gm, 'var '))
  return client
}

function listing(terminals: unknown[]): void {
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve(terminals) } as Response)))
}

describe('the phone terminal', () => {
  afterEach(() => {
    vi.useRealTimers()
    FakeSocket.made = []
  })

  // The desktop holds a synchronized frame until it closes; the phone painted
  // the half-erased ones an agent's TUI is drawn through, and flickered.
  it('holds a synchronized frame until it closes', () => {
    listing([])
    const client = load()
    const painted: string[] = []
    const frames = client.makeFrameBuffer(text => painted.push(text))
    frames.feed(`${OPEN}half`)
    expect(painted).toEqual([])
    frames.feed(CLOSE)
    expect(painted).toEqual([`${OPEN}half${CLOSE}`])
  })

  it('paints an open frame 150ms after it opened, even while more keeps coming', () => {
    vi.useFakeTimers()
    listing([])
    const client = load()
    const painted: string[] = []
    const frames = client.makeFrameBuffer(text => painted.push(text))
    frames.feed(`${OPEN}1`)
    for (let step = 0; step < 3; step += 1) {
      vi.advanceTimersByTime(60)
      frames.feed(`${step}`)
    }
    expect(painted.join('')).toBe(`${OPEN}1012`)
  })

  it('writes output that looks like a message as output', () => {
    listing([])
    const client = load()
    const written: string[] = []
    client.leaving = false
    client.term = { write: text => { written.push(text) } }
    client.connect('pty-1')
    FakeSocket.made[0].onmessage?.({ data: 'plain output' })
    FakeSocket.made[0].onmessage?.({ data: '[1,2]' })
    expect(written.join('')).toBe('plain output[1,2]')
  })

  // Opening the keyboard or the URL bar moving changes the page's height many
  // times a second, and each size sent made the agent repaint its screen.
  it('asks for the size it settles at, once', () => {
    vi.useFakeTimers()
    listing([])
    const client = load()
    client.leaving = false
    client.term = { write: () => {}, resize: () => {}, rows: 0, cols: 0 }
    client.connect('pty-1')
    const socket = FakeSocket.made[0]
    let rows = 20
    client.fit = { proposeDimensions: () => ({ rows, cols: 80 }) }
    for (let step = 0; step < 10; step += 1) {
      rows += 1
      client.askResize()
      vi.advanceTimersByTime(20)
    }
    vi.advanceTimersByTime(200)
    const resizes = socket.sent.filter(text => text.includes('"resize"'))
    expect(resizes).toEqual([JSON.stringify({ type: 'resize', rows: 30, cols: 80 })])
  })

  // The list was rebuilt every 3 seconds: a tap could land on a button just
  // replaced, and the page did the work for nothing.
  it('leaves the list as it is when nothing changed', async () => {
    listing([{ id: 'pty-1', title: 'zsh', cwd: '/tmp' }])
    const client = load()
    await client.load()
    const first = document.querySelector('#list .tb')
    await client.load()
    expect(document.querySelector('#list .tb')).toBe(first)

    listing([{ id: 'pty-1', title: 'claude', cwd: '/tmp' }])
    await client.load()
    expect(document.querySelector('#list .tb-name')?.textContent).toBe('claude')
  })
})
