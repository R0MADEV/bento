// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'

// "Rama o PR a revisar…" on the phone: the project's open PRs first, then
// its branches, suggested as one types, as on the desktop.
const source = readFileSync('daemon/bento-daemon/src/remote/web/review-targets.js', 'utf8')

interface TargetsClient {
  targetOptionsHtml: (branches: string[], prs: Array<{ number: number, title: string, headRefName?: string }>) => string
  loadTargets: (dir: string) => Promise<void>
}

function load(): TargetsClient {
  const client = globalThis as unknown as TargetsClient & { q: string }
  client.q = '?token=t'
  document.body.innerHTML = '<datalist id="rv-targets-datalist"></datalist>'
  vi.stubGlobal('esc', (text: string) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;'))
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return client
}

describe('what to review, suggested', () => {
  it('offers the open PRs first, by number and title, then the other branches', () => {
    const client = load()
    const html = client.targetOptionsHtml(['main', 'feat/a', 'DEITU-1'], [{ number: 404, title: 'Add <b>', headRefName: 'DEITU-1' }])
    const options = [...new DOMParser().parseFromString(`<datalist>${html}</datalist>`, 'text/html').querySelectorAll('option')]
    expect(options.map(option => option.value)).toEqual(['DEITU-1', 'main', 'feat/a'])
    expect(options[0].getAttribute('label')).toBe('#404 Add <b>')
  })

  it("fills the suggestions with the project's PRs and branches", async () => {
    const client = load()
    vi.stubGlobal('fetch', vi.fn((url: string) => {
      const body = url.startsWith('/api/review/prs') ? [{ number: 7, title: 'Fix', headRefName: 'fix/x' }] : ['main']
      return Promise.resolve({ ok: true, json: () => Promise.resolve(body) } as Response)
    }))
    await client.loadTargets('/repo')
    const values = [...document.querySelectorAll('#rv-targets-datalist option')].map(option => (option as HTMLOptionElement).value)
    expect(values).toEqual(['fix/x', 'main'])
  })
})
