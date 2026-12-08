// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const SOURCES = [
  'daemon/bento-daemon/src/remote/web/review.js',
  'daemon/bento-daemon/src/remote/web/review-run.js',
  'daemon/bento-daemon/src/remote/web/review-pr.js',
].map(f => readFileSync(f, 'utf8'))

interface Client {
  paintPRDiff: (text: string) => Promise<void>
  prLineComments: Array<{ path: string, line: number, anchor?: number, body: string, user?: { login: string } }>
  prThreads: unknown[]
  splitView: boolean
  q: string
}

function load(): Client {
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  vi.stubGlobal('esc', (text: string) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;'))
  vi.stubGlobal('cwd', () => '/repo')
  for (const source of SOURCES) (0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return client
}

const DIFF = ['diff --git a/src/a.ts b/src/a.ts', '@@ -1,2 +1,2 @@', ' const sin = 1', '-viejo', '+nuevo'].join('\n')

// What the daemon answers for DIFF (`bento_review::diff_lines::split_rows`).
const line = (kind: string, oldNo: number | null, newNo: number | null, text: string) => ({ kind, file: 'src/a.ts', oldNo, newNo, text })
const same = (l: ReturnType<typeof line>) => ({ left: l, right: l })
const SPLIT_ROWS = [
  same(line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts')),
  same(line('hunk', null, null, '@@ -1,2 +1,2 @@')),
  same(line('context', 1, 1, 'const sin = 1')),
  { left: line('removed', 2, null, 'viejo'), right: line('added', null, 2, 'nuevo') },
]

function daemonAnswers(rows: unknown) {
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve(rows) } as Response)))
}

describe('el diff de un PR en el móvil', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="rv-pr-diff-content"></div>'
    daemonAnswers(SPLIT_ROWS)
  })

  it('deja comentar la línea nueva en una columna', async () => {
    const client = load()
    client.splitView = false
    client.prLineComments = []
    await client.paintPRDiff(DIFF)
    expect(document.querySelectorAll('.dl-commentable').length).toBeGreaterThan(0)
  })

  it('sigue dejando comentarla en dos columnas', async () => {
    const client = load()
    client.splitView = true
    client.prLineComments = []
    await client.paintPRDiff(DIFF)
    const cell = document.querySelector<HTMLElement>('.split-add.dl-commentable')
    expect(cell?.dataset.line).toBe('2')
  })

  it('pone los comentarios de una línea bajo ella en las dos vistas', async () => {
    const client = load()
    // As the daemon answers: with the line it anchors to (`anchor`).
    client.prLineComments = [{ path: 'src/a.ts', line: 2, anchor: 2, body: 'esto sobra', user: { login: 'yo' } }]
    for (const split of [false, true]) {
      document.body.innerHTML = '<div id="rv-pr-diff-content"></div>'
      client.splitView = split
      await client.paintPRDiff(DIFF)
      expect(document.body.textContent, `split=${split}`).toContain('esto sobra')
    }
  })

  it('si el daemon no da las filas, lo enseña en una columna y se puede comentar igual', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.reject(new Error('sin red'))))
    const client = load()
    client.splitView = true
    client.prLineComments = []
    await client.paintPRDiff(DIFF)
    expect(document.querySelector('.split-row')).toBeNull()
    expect(document.querySelectorAll('.dl-commentable').length).toBeGreaterThan(0)
  })
})
