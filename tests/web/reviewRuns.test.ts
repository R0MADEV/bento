// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// The daemon's reviews on the phone (`/api/review/runs*`): the core decides
// what each one is and does; the page only lists, follows and asks.
const source = readFileSync('daemon/bento-daemon/src/remote/web/review-runs.js', 'utf8')

interface Run {
  id: string
  cwd: string
  base: string
  branch: string | null
  agents: string
  state: string
  stage: { index: number, total: number, agent: string } | null
  synthesis: boolean
  error: string | null
  started_at: number
  ended_at: number | null
  in_terminal?: boolean
  task?: string | null
  terminals?: string[]
  activity?: string | null
}

interface Group {
  project: string
  name: string
  rows: Run[]
}

interface RunsClient {
  runStateLabel: (run: Run) => string
  runActions: (run: Run) => string[]
  runTitle: (run: Run) => string
  renderRuns: () => void
  showGroups: (groups: Group[]) => void
  toggleRunGroup: (project: string) => void
  startReview: () => Promise<void>
  stopReview: () => Promise<void>
  followRun: (id: string) => void
  pollRuns: () => Promise<void>
  openReviewTerminal: (id: string) => void
  tapRun: (id: string) => void
  backToReview: boolean
  reviewRuns: Run[]
  selectedRunId: string | null
  reviewRunId: string | null
  reviewSessionId: string | null
  reviewSessionAgent: string | null
  reviewSse: unknown
}

function run(fields: Partial<Run> = {}): Run {
  return { id: 'r1', cwd: '/repo', base: 'main', branch: 'feat/a', agents: 'claude', state: 'running', stage: null, synthesis: false, error: null, started_at: Date.now(), ended_at: null, ...fields }
}

const attached: Array<[string, string]> = []

// The reports shown above a review's terminal (`review-report.js`).
const shownReports: string[] = []

const sources: Array<{ url: string, closed: boolean, onmessage: (e: { data: string }) => void, onerror: () => void }> = []

function load(): RunsClient {
  const client = globalThis as unknown as RunsClient & { q: string }
  client.q = '?token=t'
  // review.js owns these on the page: what is followed and its session.
  client.reviewSse = null
  client.reviewRunId = null
  client.reviewSessionId = null
  client.reviewSessionAgent = null
  document.body.innerHTML = `
    <section id="page-review" style="display:flex"></section>
    <input id="rv-base" value="main"><input id="rv-branch" value="feat/a"><textarea id="rv-context"></textarea>
    <div id="rv-runs"></div><div id="rv-summary"></div>
    <div id="rv-output"></div><div id="rv-progress"></div><div id="rv-progress-status"></div>
    <div id="rv-progress-meta"></div><div id="rv-progress-stream"></div><div id="rv-progress-toggle"></div>
    <button id="rv-start"></button><button id="rv-stop"></button>`
  vi.stubGlobal('cwd', () => '/repo')
  // As the page's own (`shared.js`): quotes too, or an id breaks its onclick.
  vi.stubGlobal('esc', (text: string) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;'))
  vi.stubGlobal('agentLabel', (id: string) => id === 'claude' ? 'Claude' : id)
  vi.stubGlobal('selectedAgents', () => ['claude'])
  vi.stubGlobal('contextParam', () => '')
  vi.stubGlobal('hideChat', vi.fn())
  vi.stubGlobal('showChat', vi.fn())
  vi.stubGlobal('mdToHtml', (text: string) => `<p>${text}</p>`)
  vi.stubGlobal('paintPinnedSoon', (_el: HTMLElement, render: () => void) => render())
  shownReports.length = 0
  vi.stubGlobal('showReviewReport', (id: string) => { shownReports.push(id) })
  attached.length = 0
  vi.stubGlobal('attach', (id: string, title: string) => { attached.push([id, title]) })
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

// The reviews by project, as the daemon groups them.
function group(project: string, rows: Run[]): Group {
  return { project, name: project.split('/').pop() ?? project, rows }
}

// `answer` for the command asked; the list, as the daemon gives it, for the rest.
function fetchSpy(answer: unknown = {}, list: unknown[] = []) {
  const spy = vi.fn((url: string, _init?: RequestInit) => {
    const isTheList = url.startsWith('/api/review/runs/groups?')
    const body = isTheList ? list : answer
    return Promise.resolve({ ok: true, json: () => Promise.resolve(body) } as Response)
  })
  vi.stubGlobal('fetch', spy)
  return spy
}

function urls(spy: ReturnType<typeof fetchSpy>): string[] {
  return spy.mock.calls.map(call => String(call[0]))
}

const send = (event: object) => sources[sources.length - 1].onmessage({ data: JSON.stringify(event) })

describe("the daemon's reviews on the phone", () => {
  beforeEach(() => { vi.useRealTimers() })

  it('says where each review is, as the core tells it', () => {
    const client = load()
    expect(client.runStateLabel(run({ state: 'queued' }))).toBe('en cola')
    expect(client.runStateLabel(run({ stage: { index: 2, total: 3, agent: 'claude' } }))).toBe('2/3 · Claude')
    expect(client.runStateLabel(run({ synthesis: true, stage: { index: 3, total: 3, agent: 'claude' } }))).toBe('verificando')
    expect(client.runStateLabel(run())).toBe('analizando')
    expect(client.runStateLabel(run({ state: 'done' }))).toBe('terminada')
    expect(client.runStateLabel(run({ state: 'failed' }))).toBe('fallida')
    expect(client.runStateLabel(run({ state: 'cancelled' }))).toBe('cancelada')
    expect(client.runStateLabel(run({ state: 'interrupted' }))).toBe('interrumpida')
  })

  it('offers what each review can still do', () => {
    const client = load()
    expect(client.runActions(run({ state: 'running' }))).toEqual(['stop'])
    expect(client.runActions(run({ state: 'queued' }))).toEqual(['stop'])
    expect(client.runActions(run({ state: 'done' }))).toEqual(['dismiss'])
    for (const state of ['failed', 'cancelled', 'interrupted']) {
      expect(client.runActions(run({ state }))).toEqual(['relaunch', 'dismiss'])
    }
  })

  it('names a review by its branch, or the uncommitted changes without one', () => {
    const client = load()
    expect(client.runTitle(run())).toBe('feat/a')
    expect(client.runTitle(run({ branch: null }))).toBe('cambios actuales')
  })

  it('lists the reviews of the project, the one followed marked', () => {
    const client = load()
    client.selectedRunId = 'r1'
    client.showGroups([group('/repo', [run({ id: 'r2', branch: 'feat/b', state: 'queued' }), run({ id: 'r1', state: 'done' })])])
    const rows = document.querySelectorAll('#rv-runs .rv-run')
    expect(rows).toHaveLength(2)
    expect(rows[0].textContent).toContain('feat/b')
    expect(rows[0].textContent).toContain('en cola')
    expect(rows[1].classList.contains('active')).toBe(true)
  })

  // As Tasks lists the tasks: every project, its reviews under it.
  describe('by project, as Tasks', () => {
    it('lists the reviews of every project under its name and count', () => {
      const client = load()
      client.showGroups([
        group('/r/deitu', [run({ id: 'd1', cwd: '/r/deitu' })]),
        group('/r/ivoz', [run({ id: 'i1', cwd: '/r/ivoz' }), run({ id: 'i2', cwd: '/r/ivoz', branch: 'feat/b' })]),
      ])
      const heads = [...document.querySelectorAll<HTMLElement>('#rv-runs .rv-group')]
      expect(heads.map(head => head.querySelector('.rv-group-name')?.textContent)).toEqual(['deitu', 'ivoz'])
      expect(heads.map(head => head.querySelector('.rv-group-count')?.textContent)).toEqual(['1', '2'])
      expect(document.querySelectorAll('#rv-runs .rv-run')).toHaveLength(3)
      expect(client.reviewRuns.map(r => r.id)).toEqual(['d1', 'i1', 'i2'])
    })

    it('folds a project away and back', () => {
      const client = load()
      client.showGroups([group('/r/deitu', [run({ id: 'd1' })]), group('/r/ivoz', [run({ id: 'i1' })])])
      client.toggleRunGroup('/r/deitu')
      expect(document.querySelectorAll('#rv-runs .rv-run')).toHaveLength(1)
      expect(document.querySelector('#rv-runs .rv-group')?.classList.contains('collapsed')).toBe(true)
      client.toggleRunGroup('/r/deitu')
      expect(document.querySelectorAll('#rv-runs .rv-run')).toHaveLength(2)
    })

    it('says whether its agent is at work or waiting, and in which folder', () => {
      const client = load()
      client.showGroups([group('/r/ivoz', [
        run({ id: 'a', activity: 'working', task: '/r/ivoz-PROVIDER-1' }),
        run({ id: 'b', activity: 'waiting', task: '/r/ivoz-PROVIDER-2' }),
      ])])
      const rows = [...document.querySelectorAll<HTMLElement>('#rv-runs .rv-run')]
      expect(rows[0].textContent).toContain('trabajando')
      expect(rows[0].textContent).toContain('ivoz-PROVIDER-1')
      expect(rows[1].textContent).toContain('esperándote')
    })

    it('asks for every project at once, whichever is open', async () => {
      const client = load()
      const fetched = fetchSpy({}, [group('/r/deitu', [run({ id: 'd1' })])])
      await client.pollRuns()
      expect(urls(fetched)[0]).toBe('/api/review/runs/groups?token=t')
      expect(client.reviewRuns.map(r => r.id)).toEqual(['d1'])
    })
  })

  it('launches a review on the daemon and follows the one it answers with', async () => {
    const client = load()
    const fetched = fetchSpy({ run_id: 'r9', fresh: false })
    await client.startReview()
    const [url, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(url).toContain('/api/review/runs/start?token=t')
    expect(url).toContain('branch=feat%2Fa')
    expect(url).toContain('agents=claude')
    expect(init.method).toBe('POST')
    expect(client.selectedRunId).toBe('r9')
    expect(sources[0].url).toBe('/api/review/runs/follow?token=t&run_id=r9')
  })

  it('starting another review leaves the one followed running', async () => {
    const client = load()
    fetchSpy({ run_id: 'r1', fresh: true })
    await client.startReview()
    const fetched = fetchSpy({ run_id: 'r2', fresh: true })
    await client.startReview()
    expect(urls(fetched).some(url => url.includes('/cancel'))).toBe(false)
    expect(sources[0].closed).toBe(true)
    expect(sources[1].url).toContain('run_id=r2')
  })

  it('keeps the run and session the daemon names and paints its document', () => {
    const client = load()
    client.followRun('r1')
    send({ kind: 'run', value: 'r1' })
    send({ kind: 'session', value: { agent: 'claude', id: 's-1' } })
    send({ kind: 'batch', value: { index: 1, total: 1, agent: 'claude', label: 'todo' } })
    send({ kind: 'text', value: 'parcial' })
    send({ kind: 'document', value: '# Informe' })
    expect(client.reviewRunId).toBe('r1')
    expect(client.reviewSessionAgent).toBe('claude')
    expect(client.reviewSessionId).toBe('s-1')
    expect(document.getElementById('rv-output')?.innerHTML).toBe('<p># Informe</p>')
  })

  it("closes the stream at the review's end, so the browser does not hear it again", () => {
    const client = load()
    client.followRun('r1')
    send({ kind: 'done' })
    expect(sources[0].closed).toBe(true)
    expect(client.reviewSse).toBeNull()
  })

  it('shows the error the daemon sends', () => {
    const client = load()
    client.followRun('r1')
    send({ kind: 'error', value: 'sin red' })
    expect(document.getElementById('rv-output')?.textContent).toBe('sin red')
  })

  it('stopping cancels the review on the daemon, not only the stream', async () => {
    const client = load()
    client.reviewRuns = [run({ id: 'r1', state: 'running' })]
    client.followRun('r1')
    const fetched = fetchSpy([])
    await client.stopReview()
    const [url, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(url).toBe('/api/review/runs/cancel?token=t&run_id=r1')
    expect(init.method).toBe('POST')
  })

  it('picking another review only stops following the one before', () => {
    const client = load()
    const fetched = fetchSpy([])
    client.followRun('r1')
    client.followRun('r2')
    expect(sources[0].closed).toBe(true)
    expect(urls(fetched).some(url => url.includes('/cancel'))).toBe(false)
  })

  it('asks for the list only while the review screen is on view', async () => {
    const client = load()
    const fetched = fetchSpy({}, [group('/repo', [run()])])
    await client.pollRuns()
    expect(urls(fetched)[0]).toBe('/api/review/runs/groups?token=t')
    expect(client.reviewRuns).toHaveLength(1)

    ;(document.getElementById('page-review') as HTMLElement).style.display = 'none'
    const hidden = fetchSpy([])
    await client.pollRuns()
    expect(hidden).not.toHaveBeenCalled()
  })

  it('sums up the reviews as the desktop does: finished of all, and running', () => {
    const client = load()
    client.showGroups([group('/repo', [run({ id: 'a', state: 'done' }), run({ id: 'b', state: 'failed' }), run({ id: 'c' })])])
    expect(document.getElementById('rv-summary')?.textContent).toBe('Terminadas 1/3 · En curso 1')
  })

  // A review is done by agents in terminals of the branch's task: launching
  // one opens its terminal, where it can go on as a conversation.
  describe('in terminals', () => {
    it('launches it in terminals and opens the first one', async () => {
      const client = load()
      const fetched = fetchSpy({ run_id: 'r9', fresh: true, task: '/repo-a', terminals: ['pty-review-r9-0', 'pty-review-r9-1'], error: null })
      await client.startReview()
      expect(urls(fetched)[0]).toContain('terminal=true')
      expect(attached[0][0]).toBe('pty-review-r9-0')
      expect(document.getElementById('page-review')?.style.display).toBe('none')
      expect(client.backToReview).toBe(true)
    })

    it('says why it could not start and opens nothing', async () => {
      const client = load()
      fetchSpy({ run_id: 'r9', fresh: true, task: null, terminals: [], error: 'la rama feat/x no existe' })
      await client.startReview()
      expect(attached).toHaveLength(0)
      expect(document.getElementById('rv-output')?.textContent).toContain('la rama feat/x no existe')
    })

    it('a live one opens its terminal when tapped; a finished one shows its report', () => {
      const client = load()
      client.showGroups([group('/repo', [
        run({ id: 'r1', in_terminal: true, terminals: ['pty-review-r1-0'] }),
        run({ id: 'r2', state: 'done', in_terminal: true, terminals: ['pty-review-r2-0'] }),
      ])])
      const rows = document.querySelectorAll<HTMLElement>('#rv-runs .rv-run')
      expect(rows[0].getAttribute('onclick')).toBe('tapRun("r1")')
      client.tapRun('r1')
      expect(attached[0][0]).toBe('pty-review-r1-0')
      client.tapRun('r2')
      expect(attached).toHaveLength(1)
      expect(client.selectedRunId).toBe('r2')
      expect(sources[sources.length - 1].url).toContain('run_id=r2')
    })

    it('opening its terminal shows its report above it', async () => {
      const client = load()
      fetchSpy({ run_id: 'r9', fresh: true, task: '/repo-a', terminals: ['pty-review-r9-0'], error: null })
      await client.startReview()
      expect(shownReports).toEqual(['r9'])
    })

    it('a finished one whose agent is still in its terminal opens there, its report on top', () => {
      const client = load()
      client.showGroups([group('/repo', [run({ id: 'r3', state: 'done', in_terminal: true, terminals: ['pty-review-r3-0'], activity: 'waiting' })])])
      client.tapRun('r3')
      expect(attached[0][0]).toBe('pty-review-r3-0')
      expect(shownReports).toEqual(['r3'])
    })

    it('a review with several agents offers each one its terminal', () => {
      const client = load()
      client.showGroups([group('/repo', [run({ id: 'r1', state: 'done', in_terminal: true, terminals: ['pty-review-r1-0', 'pty-review-r1-1'] })])])
      const buttons = [...document.querySelectorAll<HTMLElement>('#rv-runs .rv-run-term')]
      expect(buttons.map(button => button.textContent)).toEqual(['Terminal 1', 'Terminal 2'])
      expect(buttons[1].getAttribute('onclick')).toContain('openReviewTerminal("pty-review-r1-1","r1")')
      client.openReviewTerminal('pty-review-r1-1')
      expect(attached[0][0]).toBe('pty-review-r1-1')
    })
  })
})
