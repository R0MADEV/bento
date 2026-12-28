// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// The report of a review done in a terminal, above its agent's terminal on
// the phone: the core gives it (`runs/follow`), the page paints and deletes it.
const source = readFileSync('daemon/bento-daemon/src/remote/web/review-report.js', 'utf8')

interface ReportClient {
  showReviewReport: (id: string) => void
  leaveReviewReport: () => void
  toggleReviewReport: () => void
  deleteReviewReport: () => Promise<void>
}

const sources: Array<{ url: string, closed: boolean, onmessage: (e: { data: string }) => void, onerror: () => void }> = []
const send = (event: object) => sources[sources.length - 1].onmessage({ data: JSON.stringify(event) })
const byId = (id: string) => document.getElementById(id) as HTMLElement

function load(): ReportClient {
  const client = globalThis as unknown as ReportClient & { q: string }
  client.q = '?token=t'
  document.body.innerHTML = `
    <div id="rv-term-report" style="display:none">
      <button id="rv-term-report-caret"></button>
      <button id="rv-term-report-delete"></button>
      <div id="rv-term-report-body"></div>
    </div>`
  vi.stubGlobal('mdToHtml', (text: string) => `<p>${text}</p>`)
  sources.length = 0
  vi.stubGlobal('EventSource', class {
    url: string
    closed = false
    onmessage = (_e: { data: string }) => {}
    onerror = () => {}
    constructor(url: string) { this.url = url; sources.push(this as never) }
    close() { this.closed = true }
  })
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return client
}

describe("a review's report above its terminal", () => {
  beforeEach(() => { localStorage.clear() })

  it('says the agent is at it, then shows the report once it is written', () => {
    const client = load()
    client.showReviewReport('r1')
    expect(byId('rv-term-report').style.display).toBe('flex')
    expect(sources[0].url).toBe('/api/review/runs/follow?token=t&run_id=r1')
    expect(byId('rv-term-report-body').textContent).toContain('terminal')
    expect(byId('rv-term-report-delete').style.display).toBe('none')
    send({ kind: 'document', value: '# Informe' })
    expect(byId('rv-term-report-body').innerHTML).toContain('# Informe')
    expect(byId('rv-term-report-delete').style.display).toBe('')
  })

  it('says so when the review ended without one', () => {
    const client = load()
    client.showReviewReport('r1')
    send({ kind: 'done' })
    expect(byId('rv-term-report-body').textContent).toContain('no dejó informe')
    expect(sources[0].closed).toBe(true)
  })

  it('deletes the report only once it is confirmed', async () => {
    const client = load()
    client.showReviewReport('r1')
    send({ kind: 'document', value: '# Informe' })
    const fetched = vi.fn(() => Promise.resolve({ ok: true } as Response))
    vi.stubGlobal('fetch', fetched)
    vi.stubGlobal('confirm', () => false)
    await client.deleteReviewReport()
    expect(fetched).not.toHaveBeenCalled()
    vi.stubGlobal('confirm', () => true)
    await client.deleteReviewReport()
    expect(fetched).toHaveBeenCalledWith('/api/review/runs/report?token=t&run_id=r1', { method: 'DELETE' })
    expect(byId('rv-term-report-body').textContent).toContain('borrado')
    expect(byId('rv-term-report-delete').style.display).toBe('none')
  })

  it('folds and stays folded for the next one', () => {
    const client = load()
    client.showReviewReport('r1')
    client.toggleReviewReport()
    expect(byId('rv-term-report-body').style.display).toBe('none')
    expect(byId('rv-term-report-caret').textContent).toBe('▸')
    client.showReviewReport('r2')
    expect(byId('rv-term-report-body').style.display).toBe('none')
    client.toggleReviewReport()
    expect(byId('rv-term-report-body').style.display).toBe('')
  })

  it('leaving the terminal stops following and hides it', () => {
    const client = load()
    client.showReviewReport('r1')
    client.leaveReviewReport()
    expect(sources[0].closed).toBe(true)
    expect(byId('rv-term-report').style.display).toBe('none')
  })
})
