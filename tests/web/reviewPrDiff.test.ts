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

// What the daemon answers for DIFF in one column (`bento_review::diff_lines`).
const LINES = [
  line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts'),
  line('hunk', null, null, '@@ -1,2 +1,2 @@'),
  line('context', 1, 1, 'const sin = 1'),
  line('removed', 2, null, 'viejo'),
  line('added', null, 2, 'nuevo'),
]

function daemonAnswers() {
  const answer = (url: string) => url.startsWith('/api/review/diff/lines') ? LINES : SPLIT_ROWS
  vi.stubGlobal('fetch', vi.fn((url: string) => Promise.resolve({ ok: true, json: () => Promise.resolve(answer(url)) } as Response)))
}

describe('el diff de un PR en el móvil', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="rv-pr-diff-content"></div>'
    daemonAnswers()
  })

  it('deja comentar la línea nueva en una columna, con el número del daemon', async () => {
    const client = load()
    client.splitView = false
    client.prLineComments = []
    await client.paintPRDiff(DIFF)
    const lines: string[] = []
    for (const row of document.querySelectorAll<HTMLElement>('.dl-commentable')) lines.push(row.dataset.line ?? '')
    expect(lines).toEqual(['1', '2'])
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

  it('si el daemon no da las líneas, enseña el diff tal cual y sin anclas antes que con anclas malas', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.reject(new Error('sin red'))))
    const client = load()
    client.prLineComments = []
    for (const split of [false, true]) {
      document.body.innerHTML = '<div id="rv-pr-diff-content"></div>'
      client.splitView = split
      await client.paintPRDiff(DIFF)
      expect(document.querySelector('.split-row'), `split=${split}`).toBeNull()
      expect(document.querySelector('.dl-commentable'), `split=${split}`).toBeNull()
      expect(document.querySelector('.dl-raw')?.textContent, `split=${split}`).toBe(DIFF)
    }
  })
})
