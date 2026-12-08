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

describe('la lista de terminales del móvil', () => {
  it('no enseña las terminales de una tarea, como el escritorio y la CLI', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({
      ok: true,
      json: () => Promise.resolve([
        { id: 'pty-1', title: 'general', cwd: '/r', scope: null },
        { id: 'pty-2', title: 'de la tarea', cwd: '/r/wt', scope: 'task:/r/wt' },
        { id: 'pty-3', title: 'de antes', cwd: '/r' },
      ]),
    } as Response)))
    const client = load()
    await client.load()
    const names = [...document.querySelectorAll('.tb-name')].map(el => el.textContent)
    expect(names).toEqual(['general', 'de antes'])
  })

  it('con solo terminales de tareas dice que no hay ninguna', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({
      ok: true,
      json: () => Promise.resolve([{ id: 'pty-2', title: 'de la tarea', cwd: '/r/wt', scope: 'task:/r/wt' }]),
    } as Response)))
    const client = load()
    await client.load()
    expect(document.getElementById('list')?.textContent).toContain('No hay terminales abiertos')
  })
})
