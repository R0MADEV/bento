// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const SOURCE = readFileSync('daemon/bento-daemon/src/remote/web/review-run.js', 'utf8')

interface Client {
  q: string
  loadReviewContext: () => Promise<void>
  contextParam: () => string
}

function load(): Client {
  const client = globalThis as unknown as Client
  client.q = '?token=t'
  vi.stubGlobal('cwd', () => '/repo')
  ;(0, eval)(SOURCE.replace(/^(let|const) /gm, 'var '))
  return client
}

const box = (): HTMLTextAreaElement => document.getElementById('rv-context') as HTMLTextAreaElement
const branch = (): HTMLInputElement => document.getElementById('rv-branch') as HTMLInputElement
const answer = (text: string): void => { vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(text)))) }

// Kept by the daemon (`bento_review::author_context`), whichever client said it.
describe("the phone's review context", () => {
  beforeEach(() => { document.body.innerHTML = '<textarea id="rv-context"></textarea><input id="rv-branch" value="feat/a">' })

  it('opens with what was last said about the branch', async () => {
    const client = load()
    answer('look at x')
    await client.loadReviewContext()
    expect(fetch).toHaveBeenCalledWith('/api/review/context?token=t&cwd=%2Frepo&branch=feat%2Fa')
    expect(box().value).toBe('look at x')
  })

  it('does not write over what is being typed', async () => {
    const client = load()
    answer('kept')
    const loading = client.loadReviewContext()
    box().value = 'mine'
    await loading
    expect(box().value).toBe('mine')
  })

  it('does not carry it over to another branch', async () => {
    const client = load()
    answer('about a')
    await client.loadReviewContext()
    branch().value = 'feat/b'
    answer('')
    await client.loadReviewContext()
    expect(box().value).toBe('')
  })

  it('takes what was typed to the branch picked next, until a review sends it', async () => {
    const client = load()
    answer('')
    await client.loadReviewContext()
    box().value = 'mine'
    branch().value = 'feat/b'
    answer('about b')
    await client.loadReviewContext()
    expect(box().value).toBe('mine')

    client.contextParam()
    branch().value = 'feat/c'
    answer('about c')
    await client.loadReviewContext()
    expect(box().value).toBe('about c')
  })

  it('sends an emptied box, but not one whose text has not landed', async () => {
    const client = load()
    expect(client.contextParam()).toBe('')
    answer('kept')
    await client.loadReviewContext()
    expect(client.contextParam()).toBe('&context=kept')
    box().value = ''
    expect(client.contextParam()).toBe('&context=')
  })
})
