// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const SOURCES = [
  'daemon/bento-daemon/src/remote/web/review.js',
  'daemon/bento-daemon/src/remote/web/review-run.js',
  'daemon/bento-daemon/src/remote/web/review-pr.js',
].map(f => readFileSync(f, 'utf8'))

interface Comment { id?: number, path: string, line: number, anchor?: number, body: string, user?: { login: string } }

interface Client {
  paintPRDiff: (items: unknown[], split: boolean) => void
  openPR: (number: number, title: string) => Promise<void>
  toggleResolved: (id: number) => Promise<void>
  prLineComments: Comment[]
  prThreads: unknown[]
  splitView: boolean
  currentPR: number | null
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

// What the daemon answers for a one-file diff (`bento_review::diff_lines`).
const line = (kind: string, oldNo: number | null, newNo: number | null, text: string, file = 'src/a.ts') => ({ kind, file, oldNo, newNo, text })
const same = (l: ReturnType<typeof line>) => ({ left: l, right: l })
const SPLIT_ROWS = [
  same(line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts')),
  same(line('hunk', null, null, '@@ -1,2 +1,2 @@')),
  same(line('context', 1, 1, 'const sin = 1')),
  { left: line('removed', 2, null, 'viejo'), right: line('added', null, 2, 'nuevo') },
]
const LINES = [
  line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts'),
  line('hunk', null, null, '@@ -1,2 +1,2 @@'),
  line('context', 1, 1, 'const sin = 1'),
  line('removed', 2, null, 'viejo'),
  line('added', null, 2, 'nuevo'),
]

const COMMENT: Comment = { id: 7, path: 'src/a.ts', line: 2, anchor: 2, body: 'esto sobra', user: { login: 'yo' } }

const PAGE = `
  <select id="rv-project"><option value="/repo" selected>repo</option></select>
  <div id="rv-pr-view"></div><div id="rv-pr-title"></div>
  <div class="rv-pr-tab"></div><div class="rv-pr-tab"></div><div class="rv-pr-tab"></div>
  <div class="pr-subpage" id="rv-pr-page-diff"><div id="rv-pr-diff-content"></div></div>
  <div class="pr-subpage" id="rv-pr-page-comments"><div id="rv-comments-list"></div></div>
  <div class="pr-subpage" id="rv-pr-page-submit"></div>`

interface Answer { ok: boolean, json?: unknown, text?: string }
type Route = (url: string, init?: RequestInit) => Answer | Promise<Answer>

function daemon(route: Route) {
  const calls: Array<{ url: string, method: string }> = []
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    calls.push({ url, method: init?.method ?? 'GET' })
    const answer = await route(url, init)
    return { ok: answer.ok, json: () => Promise.resolve(answer.json), text: () => Promise.resolve(answer.text ?? '') } as Response
  }))
  return calls
}

const flush = () => new Promise(resolve => setTimeout(resolve, 0))

describe('el diff de un PR en el móvil', () => {
  beforeEach(() => {
    document.body.innerHTML = PAGE
  })

  it('deja comentar la línea nueva en una columna, con el número del daemon', () => {
    const client = load()
    client.prLineComments = []
    client.paintPRDiff(LINES, false)
    const lines: string[] = []
    for (const row of document.querySelectorAll<HTMLElement>('.dl-commentable')) lines.push(row.dataset.line ?? '')
    expect(lines).toEqual(['1', '2'])
  })

  it('sigue dejando comentarla en dos columnas', () => {
    const client = load()
    client.prLineComments = []
    client.paintPRDiff(SPLIT_ROWS, true)
    expect(document.querySelector<HTMLElement>('.split-add.dl-commentable')?.dataset.line).toBe('2')
  })

  it('pone los comentarios de una línea bajo ella en las dos vistas', () => {
    const client = load()
    client.prLineComments = [COMMENT]
    client.paintPRDiff(LINES, false)
    expect(document.body.textContent).toContain('esto sobra')
    document.body.innerHTML = PAGE
    client.paintPRDiff(SPLIT_ROWS, true)
    expect(document.body.textContent).toContain('esto sobra')
  })

  // The conversations were waited for before the diff was even asked, and the
  // diff then went to the daemon and back to be numbered.
  it('pide el diff ya numerado a la vez que las conversaciones, y lo pinta sin esperarlas', async () => {
    let answerThreads!: () => void
    const threadsReady = new Promise<void>(resolve => { answerThreads = resolve })
    const calls = daemon(async url => {
      if (url.startsWith('/api/review/pr/diff_lines')) return { ok: true, json: LINES }
      await threadsReady
      if (url.startsWith('/api/review/pr/line_comments')) return { ok: true, json: [COMMENT] }
      return { ok: true, json: [] }
    })
    const client = load()
    client.splitView = false
    const opening = client.openPR(5, 'título')
    await flush()
    await flush()

    const asked = calls.map(call => call.url.split('?')[0])
    expect(asked).toContain('/api/review/pr/diff_lines')
    expect(asked).toContain('/api/review/pr/line_comments')
    expect(document.querySelector('.dl-commentable')).not.toBeNull()
    expect(document.body.textContent).not.toContain('esto sobra')

    answerThreads()
    await opening
    await flush()
    await flush()
    expect(document.body.textContent).toContain('esto sobra')
    expect(calls.some(call => call.url.startsWith('/api/review/diff/'))).toBe(false)
  })

  it('si el daemon no puede dar el diff, lo dice', async () => {
    daemon(url => url.startsWith('/api/review/pr/diff_lines') ? { ok: false, text: 'gh no responde' } : { ok: true, json: [] })
    const client = load()
    await client.openPR(5, 'título')
    await flush()
    expect(document.getElementById('rv-pr-diff-content')?.textContent).toContain('gh no responde')
  })

  // A big PR was painted in one go, every file at once.
  it('pinta los primeros archivos y el resto cuando se piden', () => {
    const client = load()
    client.prLineComments = []
    const many: unknown[] = []
    for (let index = 0; index < 12; index += 1) {
      const file = `src/f${index}.ts`
      many.push(line('header', null, null, `diff --git a/${file} b/${file}`, file), line('added', null, 1, 'x', file))
    }
    client.paintPRDiff(many, false)
    const painted = () => new Set([...document.querySelectorAll<HTMLElement>('.dl-commentable')].map(row => row.dataset.file))
    expect(painted().size).toBe(5)

    document.querySelector<HTMLElement>('.pr-file-more')?.click()
    expect(painted().size).toBe(6)
  })

  // Resolving or answering one comment fetched and repainted the whole diff.
  it('al resolver un comentario solo vuelve a poner los comentarios', async () => {
    let resolved: number[] = []
    const calls = daemon(url => {
      if (url.startsWith('/api/review/pr/diff_lines')) return { ok: true, json: LINES }
      if (url.startsWith('/api/review/pr/line_comments')) return { ok: true, json: [COMMENT] }
      if (url.startsWith('/api/review/pr/resolved')) return { ok: true, json: resolved }
      return { ok: true, json: [] }
    })
    const client = load()
    await client.openPR(5, 'título')
    await flush()
    await flush()
    const before = calls.length
    resolved = [7]

    await client.toggleResolved(7)
    await flush()

    const after = calls.slice(before).map(call => call.url.split('?')[0])
    expect(after).not.toContain('/api/review/pr/diff_lines')
    expect(document.querySelectorAll('.pr-line-comment')).toHaveLength(1)
    expect(document.querySelector('.pr-line-comment--resolved')).not.toBeNull()
  })
})
