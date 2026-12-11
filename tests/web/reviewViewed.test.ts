// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const SOURCE = readFileSync('daemon/bento-daemon/src/remote/web/review-run.js', 'utf8')

interface Client {
  q: string
  reviewViewed: string[]
  loadFiles: () => Promise<void>
  toggleViewed: (path: string, event: Event) => Promise<void>
  renderFiles: () => void
}

let requests: Array<{ url: string; body?: string }>

function load(branch: string): Client {
  document.body.innerHTML = `
    <select id="rv-project"><option value="/repo" data-branch="main">repo · a  ·  main</option></select>
    <input id="rv-branch" value="${branch}"><input id="rv-files-base" value="origin/main">
    <div id="rv-branch-info"></div><span id="rv-branch-current"></span><span id="rv-branch-base"></span>
    <div id="rv-files-filter"></div><div id="rv-files-list"></div>`
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  vi.stubGlobal('cwd', () => '/repo')
  vi.stubGlobal('esc', String)
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: { body?: string }) => {
    requests.push({ url, body: init?.body })
    return new Response('[]')
  }))
  ;(0, eval)(SOURCE.replace(/^(let|const) /gm, 'var '))
  client.renderFiles = () => {}
  return client
}

// The marks are the reviewed branch's (`bento_review::viewed`): without
// naming it the daemon takes the one checked out on the Mac.
describe('the phone marks the files of the branch it reviews', () => {
  beforeEach(() => { requests = [] })

  it('reads and keeps them under that branch', async () => {
    const client = load('feat/a')
    await client.loadFiles()
    expect(requests.find(r => r.url.startsWith('/api/review/viewed'))!.url).toContain('&branch=feat%2Fa')
    await client.toggleViewed('src/a.ts', new Event('click'))
    expect(JSON.parse(requests.at(-1)!.body!)).toEqual({ cwd: '/repo', branch: 'feat/a', base: 'origin/main', paths: ['src/a.ts'] })
  })

  it('says which branch is on screen: the one picked, else the one checked out', async () => {
    await load('feat/a').loadFiles()
    expect(document.getElementById('rv-branch-current')!.textContent).toBe('feat/a')
    await load('').loadFiles()
    expect(document.getElementById('rv-branch-current')!.textContent).toBe('main')
  })
})
