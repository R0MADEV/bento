// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// The two scripts the daemon serves to the phone, loaded the way the browser
// loads them: the file list lives in one and the diff rendering in the other.
const SOURCES = [
  'daemon/bento-daemon/src/remote/web/review.js',
  'daemon/bento-daemon/src/remote/web/review-run.js',
].map(f => readFileSync(f, 'utf8'))

interface Client {
  fileTree: boolean
  reviewFiles: Array<{ path: string, status?: string }>
  reviewViewed: string[]
  renderFiles: () => Promise<void>
  toggleFileTree: () => void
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

describe('the phone file list', () => {
  beforeEach(() => { document.body.innerHTML = '' })

  it('in tree mode it shows the file name without repeating its folder', async () => {
    const client = load()
    document.body.innerHTML = `
      <input id="rv-files-base" value="main">
      <div id="rv-files-filter"></div>
      <span id="rv-files-count"></span>
      <div id="rv-files-list"></div>`
    client.reviewFiles = [{ path: 'src/panels/a.ts', status: 'M' }, { path: 'README.md', status: 'M' }]
    client.reviewViewed = []
    client.fileTree = true
    // The daemon's answers: both files shown, and the tree it groups them in.
    const answers: Record<string, unknown> = {
      '/api/review/file_filter': { shown: [0, 1], counts: { all: 2, added: 0, modified: 2, deleted: 0, commented: 0 }, filter: 'all' },
      '/api/review/file_tree': [{ kind: 'file', index: 1 }, { kind: 'dir', name: 'src/panels' }, { kind: 'file', index: 0 }],
    }
    vi.stubGlobal('fetch', vi.fn(async (url: string) => new Response(JSON.stringify(answers[url.split('?')[0]]))))
    await client.renderFiles()

    const list = document.getElementById('rv-files-list')!
    expect(list.querySelector('.file-dir')?.textContent).toBe('src/panels')
    expect([...list.querySelectorAll('.file-path')].map(n => n.textContent)).toEqual(['README.md', 'a.ts'])
  })

  it('without a tree answer it shows the flat list', async () => {
    const client = load()
    document.body.innerHTML = `
      <input id="rv-files-base" value="main">
      <div id="rv-files-filter"></div>
      <span id="rv-files-count"></span>
      <div id="rv-files-list"></div>`
    client.reviewFiles = [{ path: 'src/a.ts', status: 'M' }]
    client.reviewViewed = []
    client.fileTree = true
    vi.stubGlobal('fetch', vi.fn(async (url: string) => url.startsWith('/api/review/file_tree')
      ? new Response('down', { status: 500 })
      : new Response(JSON.stringify({ shown: [0], counts: { all: 1, added: 0, modified: 1, deleted: 0, commented: 0 }, filter: 'all' }))))
    await client.renderFiles()

    const list = document.getElementById('rv-files-list')!
    expect(list.querySelector('.file-dir')).toBeNull()
    expect(list.querySelector('.file-path')?.textContent).toBe('src/a.ts')
  })
})
