// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'

const SOURCE = readFileSync('daemon/bento-daemon/src/remote/web/terminal.js', 'utf8')

interface Client { load: () => Promise<void>, q: string }

function load(): Client {
  document.body.innerHTML = '<input id="inp"><div id="list"></div>'
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  vi.stubGlobal('esc', (text: string) => String(text))
  ;(0, eval)(SOURCE.replace(/^(let|const) /gm, 'var '))
  return client
}

describe('the phone terminal list', () => {
  // Which terminals are general is decided by the daemon (`bento_core::belongs`):
  // the page draws what it receives, without filtering again.
  it('requests the general ones and shows all it receives', async () => {
    const fetch = vi.fn(() => Promise.resolve({
      ok: true,
      json: () => Promise.resolve([
        { id: 'pty-1', title: 'general', cwd: '/r', scope: null },
        { id: 'pty-3', title: 'de antes', cwd: '/r' },
      ]),
    } as Response))
    vi.stubGlobal('fetch', fetch)
    const client = load()
    await client.load()
    const names = [...document.querySelectorAll('.tb-name')].map(el => el.textContent)
    expect(names).toEqual(['general', 'de antes'])
    expect(fetch).toHaveBeenCalledWith('/api/terminals?token=t')
  })

  it('with no terminals it says there are none', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve([]) } as Response)))
    const client = load()
    await client.load()
    expect(document.getElementById('list')?.textContent).toContain('No hay terminales abiertos')
  })

  // What each terminal is doing is told by the core (`bento_core::activity`): the page
  // only puts it into words, like the desktop, the CLI and the app.
  it('says which terminal is calling or waiting for you', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({
      ok: true,
      json: () => Promise.resolve([
        { id: 'pty-1', title: 'claude', cwd: '/r', activity: 'waiting', attention: 'bell' },
        { id: 'pty-2', title: 'codex', cwd: '/r', activity: 'waiting', attention: 'waiting' },
        { id: 'pty-3', title: 'zsh', cwd: '/r', activity: 'idle', attention: null },
      ]),
    } as Response)))
    const client = load()
    await client.load()
    const said = [...document.querySelectorAll('.tb')].map(row => row.querySelector('.tb-activity')?.textContent ?? '')
    expect(said).toEqual(['te llama', 'esperándote', ''])
  })
})
