// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// The phone client is a plain script the daemon serves, not a module: it is
// loaded here the way the browser loads it, so its own functions are what the
// tests call. Nothing in it runs at load time.
const source = readFileSync('daemon/bento-daemon/src/remote/web/review.js', 'utf8')

interface ReviewClient {
  fmtRelDate: (iso: string) => string
  restoreReviewCheckpoint: (dir: string, base: string, runId?: string) => Promise<void>
  reviewRunId: string | null
  q: string
  leaveRunningWork: () => void
  loadProjects: () => Promise<void>
  onProjectChange: () => void
}

function load(): ReviewClient {
  const client = globalThis as unknown as ReviewClient
  // The page the daemon renders defines these around the script: the token
  // query string, the chat panel the sibling files own, and the escaper the
  // shared one exports.
  client.q = '?token=t'
  vi.stubGlobal('showChat', vi.fn())
  vi.stubGlobal('hideChat', vi.fn())
  vi.stubGlobal('esc', (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;'))
  // Its top-level state is `let`, which in the browser is exactly what the
  // sibling scripts write to. Reached from a test only as `var`, because a
  // lexical global is not a property of `globalThis`.
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return client
}

// The project and branch bar (`review-project.js`), loaded with the review
// state it reads.
function loadProject(): ReviewClient {
  const client = load()
  const projectSource = readFileSync('daemon/bento-daemon/src/remote/web/review-project.js', 'utf8')
  ;(0, eval)(projectSource.replace(/^(let|const) /gm, 'var '))
  return client
}

function fetchSpy(response?: Partial<Response>) {
  const spy = vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({}), ...response } as Response))
  vi.stubGlobal('fetch', spy)
  return spy
}

describe('the phone review client', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
  })

  it('tells how long ago a review was saved', () => {
    const client = load()
    const minutesAgo = (mins: number) => new Date(Date.now() - mins * 60_000).toISOString()

    expect(client.fmtRelDate(minutesAgo(0))).toBe('ahora')
    expect(client.fmtRelDate(minutesAgo(5))).toBe('5m')
    expect(client.fmtRelDate(minutesAgo(120))).toBe('2h')
    expect(client.fmtRelDate(minutesAgo(60 * 24 * 3))).toBe('3d')
  })

  it("requests the review you name, not the branch's latest", async () => {
    const client = load()
    const fetched = fetchSpy({ json: () => Promise.resolve({ content: '# informe' }) })
    document.body.innerHTML = '<div id="rv-output"></div>'

    await client.restoreReviewCheckpoint('/repo', 'main', 'run-3')

    expect(String(fetched.mock.calls[0]?.[0])).toContain('run_id=run-3')
    expect(document.getElementById('rv-output')?.innerHTML).toContain('informe')
  })

  it('with no saved review it explains the gap instead of leaving it blank', async () => {
    const client = load()
    fetchSpy({ ok: false })
    document.body.innerHTML = '<div id="rv-output">lo de antes</div>'

    await client.restoreReviewCheckpoint('/repo', 'main')

    expect(document.getElementById('rv-output')?.textContent).toContain('Elige un proyecto')
  })
})

// review-run.js fills the agent selects as it loads, so its DOM has to exist
// first — the same order the page uses.
const runSource = readFileSync('daemon/bento-daemon/src/remote/web/review-run.js', 'utf8')

interface ReviewRunClient {
  selectedAgents: () => string[]
  BENTO_AGENTS: { id: string, label: string }[]
}

function loadRun(): ReviewRunClient {
  const client = globalThis as unknown as ReviewRunClient
  document.body.innerHTML = `
    <select id="rv-agent"></select>
    <input id="rv-compare-toggle" type="checkbox">
    <select id="rv-agent-secondary"><option value=""></option></select>
    <select id="rv-agent-tertiary"><option value=""></option></select>`
  // Served by the daemon at /agents.js, generated from `bento_review::agents`.
  client.BENTO_AGENTS = [{ id: 'claude', label: 'Claude' }, { id: 'codex', label: 'Codex' }]
  ;(0, eval)(runSource.replace(/^(let|const) /gm, 'var '))
  return client
}

describe('the agents the phone runs', () => {
  it('with compare off it runs only the primary', () => {
    const client = loadRun()
    ;(document.getElementById('rv-agent') as HTMLSelectElement).value = 'codex'

    expect(client.selectedAgents()).toEqual(['codex'])
  })

  it('with compare on it adds the extra passes that are real agents', () => {
    const client = loadRun()
    ;(document.getElementById('rv-compare-toggle') as HTMLInputElement).checked = true
    ;(document.getElementById('rv-agent-secondary') as HTMLSelectElement).value = 'codex'

    // The tertiary stays at "": without filtering it out, a review would be
    // requested from an agent that does not exist.
    expect(client.selectedAgents()).toEqual(['claude', 'codex'])
  })
})

// The phone's PRs and follow-up chat: they write to GitHub from the phone,
// and until now nothing tested them.
const prSource = readFileSync('daemon/bento-daemon/src/remote/web/review-pr.js', 'utf8')
const askSource = readFileSync('daemon/bento-daemon/src/remote/web/review-ask.js', 'utf8')

interface PrClient {
  submitComment: () => Promise<void>
  submitReview: () => Promise<void>
  switchPRTab: (name: string) => void
  currentPR: number | null
}

function loadPr(): PrClient {
  const client = globalThis as unknown as PrClient
  document.body.innerHTML = `
    <div id="rv-pr-view"></div>
    <textarea id="rv-comment-text"></textarea>
    <button id="rv-comment-submit"></button>
    <textarea id="rv-submit-body"></textarea>
    <button id="rv-submit-btn"></button>
    <input type="radio" name="rv-event" value="APPROVE" checked>
    <select id="rv-project"><option value="/repo" selected>/repo</option></select>
    <div id="rv-pr-tab-diff" class="rv-pr-tab"></div>
    <div id="rv-pr-tab-comments" class="rv-pr-tab"></div>
    <div id="rv-pr-diff"></div>
    <div id="rv-pr-comments"></div>
    <div id="rv-comments-list"></div>`
  ;(globalThis as unknown as { q: string }).q = '?token=t'
  ;(0, eval)(prSource.replace(/^(let|const) /gm, 'var '))
  client.currentPR = 7
  return client
}

describe('PRs from the phone', () => {
  it('renders the PR conversation exactly as the daemon decides it', async () => {
    const client = loadPr() as unknown as { loadPRComments: () => Promise<void> }
    // What `/api/review/pr/comments` answers (`bento_review::pr_discussion`).
    const thread = [
      { author: 'eva', body: 'cambia esto', time: '2026-01-01T00:00:00Z', decision: 'CHANGES_REQUESTED' },
      { author: 'ana', body: 'hecho', time: '2026-01-02T00:00:00Z', decision: null },
    ]
    vi.stubGlobal('fmtDate', (iso: string) => iso.slice(0, 10))
    fetchSpy({ json: () => Promise.resolve(thread) })

    await client.loadPRComments()

    const items = document.querySelectorAll('#rv-comments-list .comment-item')
    expect(items).toHaveLength(2)
    expect(items[0].textContent).toContain('@eva')
    expect(items[0].querySelector('.state-CHANGES_REQUESTED')?.textContent).toBe('CHANGES REQUESTED')
    expect(items[1].querySelector('.comment-state')).toBeNull()
    expect(items[1].textContent).toContain('hecho')
  })

  it('does not send an empty comment', async () => {
    const client = loadPr()
    const fetched = fetchSpy()

    await client.submitComment()

    expect(fetched).not.toHaveBeenCalled()
  })

  it('sends the comment to the open PR and clears the box', async () => {
    const client = loadPr()
    const fetched = fetchSpy()
    const textarea = document.getElementById('rv-comment-text') as HTMLTextAreaElement
    textarea.value = '  esto está mal  '

    await client.submitComment()

    const [url, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(url).toContain('/api/review/pr/comment')
    expect(url).toContain('pr=7')
    expect(JSON.parse(String(init.body))).toEqual({ body: 'esto está mal' })
    expect(textarea.value).toBe('')
  })

  it('leaves the button usable even if the request fails', async () => {
    const client = loadPr()
    vi.stubGlobal('fetch', vi.fn(() => Promise.reject(new Error('sin red'))))
    ;(document.getElementById('rv-comment-text') as HTMLTextAreaElement).value = 'algo'
    const btn = document.getElementById('rv-comment-submit') as HTMLButtonElement

    // A button left disabled after a network failure leaves the panel dead
    // until a reload.
    await expect(client.submitComment()).rejects.toThrow('sin red')
    expect(btn.disabled).toBe(false)
  })

  it('sends the review with the chosen verdict', async () => {
    const client = loadPr()
    const fetched = fetchSpy()
    ;(document.getElementById('rv-submit-body') as HTMLTextAreaElement).value = 'ok por mí'

    await client.submitReview()

    const [, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(JSON.parse(String(init.body))).toEqual({ event: 'APPROVE', body: 'ok por mí' })
  })
})

describe('the phone follow-up chat', () => {
  function loadAsk() {
    document.body.innerHTML = `
      <div id="rv-chat"></div>
      <div id="rv-chat-msgs"><div>lo de antes</div></div>
      <textarea id="rv-ask-input"></textarea>
      <button id="rv-ask-send"></button>`
    ;(0, eval)(askSource.replace(/^(let|const) /gm, 'var '))
    return globalThis as unknown as {
      showChat: () => void
      hideChat: () => void
      sendAsk: () => void
    }
  }

  it('hiding the chat clears the earlier conversation', () => {
    const client = loadAsk()

    client.hideChat()

    // Otherwise the next review opens with the previous one's answers.
    expect(document.getElementById('rv-chat-msgs')?.innerHTML).toBe('')
    expect((document.getElementById('rv-chat') as HTMLElement).style.display).toBe('none')
  })

  it('does not send an empty question', () => {
    const client = loadAsk()
    const opened: string[] = []
    vi.stubGlobal('EventSource', class { constructor(url: string) { opened.push(url) } close() {} })
    ;(document.getElementById('rv-ask-input') as HTMLTextAreaElement).value = '   '

    client.sendAsk()

    expect(opened).toEqual([])
  })
})

// The phone's terminal client. It lives in the same daemon and until now
// could only open a shell in the home directory.
const terminalSource = readFileSync('daemon/bento-daemon/src/remote/web/terminal.js', 'utf8')

interface TerminalClient {
  newTerminalUrl: (cwd: string | null) => string
}

function loadTerminal(): TerminalClient {
  document.body.innerHTML = `
    <div id="page-terminals"></div>
    <div id="list"></div>
    <button id="newbtn"></button>
    <input id="inp">
    <div id="term"></div>
    <div id="dot"></div>`
  ;(globalThis as unknown as { q: string }).q = '?token=t'
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve([]) } as Response)))
  ;(0, eval)(terminalSource.replace(/^(let|const) /gm, 'var '))
  return globalThis as unknown as TerminalClient
}

describe('opening a terminal from the phone', () => {
  it('opens it in the project you pick', () => {
    const client = loadTerminal()

    // Without saying where, the daemon opens it in home, which is useless for
    // working on a project.
    expect(client.newTerminalUrl('/repo/bento')).toBe('/api/terminals?token=t&cwd=%2Frepo%2Fbento')
  })

  it('and without a project, wherever the daemon decides', () => {
    const client = loadTerminal()

    expect(client.newTerminalUrl(null)).toBe('/api/terminals?token=t')
  })
})

describe('searching in the phone terminal', () => {
  it('searches forwards and backwards with the same addon as the desktop', () => {
    const client = loadTerminal() as unknown as {
      searchTerminal: (addon: unknown, term: string, backwards: boolean) => void
    }
    const calls: string[] = []
    const addon = {
      findNext: (t: string) => calls.push(`next:${t}`),
      findPrevious: (t: string) => calls.push(`prev:${t}`),
    }

    client.searchTerminal(addon, 'error', false)
    client.searchTerminal(addon, 'error', true)

    expect(calls).toEqual(['next:error', 'prev:error'])
  })

  it('does not search for an empty string', () => {
    const client = loadTerminal() as unknown as {
      searchTerminal: (addon: unknown, term: string, backwards: boolean) => void
    }
    const calls: string[] = []
    const addon = { findNext: () => calls.push('x'), findPrevious: () => calls.push('x') }

    client.searchTerminal(addon, '   ', false)

    expect(calls).toEqual([])
  })
})

describe('the phone single-column diff', () => {
  type Line = { kind: string, file: string, oldNo: number | null, newNo: number | null, text: string }
  const line = (kind: string, oldNo: number | null, newNo: number | null, text: string, file = 'src/a.ts'): Line =>
    ({ kind, file, oldNo, newNo, text })
  // What the daemon answers (`bento_review::diff_lines::diff_lines`): the
  // count every client anchors comments to, so the page never counts.
  const LINES = [
    line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts'),
    line('hunk', null, null, '@@ -10,3 +10,4 @@'),
    line('context', 10, 10, 'contexto'),
    line('removed', 11, null, 'lo viejo'),
    line('added', null, 11, 'lo nuevo <b>'),
  ]

  function loadLines() {
    return load() as unknown as {
      renderLines: (lines: unknown[], path?: string) => string
      fetchDiffLines: (text: string) => Promise<unknown[]>
    }
  }

  it('numbers with what the daemon sends and anchors to the new file', () => {
    document.body.innerHTML = loadLines().renderLines(LINES)

    const anchored = document.querySelectorAll<HTMLElement>('[data-line]')
    expect(anchored).toHaveLength(2)
    expect(anchored[0].dataset.line).toBe('10')
    expect(anchored[1].dataset.line).toBe('11')
    expect(anchored[1].dataset.file).toBe('src/a.ts')
    expect(anchored[1].textContent).toContain('lo nuevo <b>')
  })

  it('does not allow commenting where GitHub anchors nothing', () => {
    document.body.innerHTML = loadLines().renderLines(LINES)

    // A deleted line is no longer in the new version; headers are not
    // code.
    expect(document.querySelector('.dl-del')?.hasAttribute('data-line')).toBe(false)
    expect(document.querySelector('.dl-hdr')?.hasAttribute('data-line')).toBe(false)
    expect(document.querySelector('.dl-del .dl-no')?.textContent).toBe('')
  })

  it('colours with the tokens the daemon sends, the same as the CLI and the phone', () => {
    // `zap` is no keyword the page would know: only the daemon's tokens say so.
    const tokened = { ...line('added', null, 4, 'zap x'), tokens: [{ kind: 'keyword', text: 'zap' }, { kind: 'plain', text: ' x' }] }
    document.body.innerHTML = loadLines().renderLines([tokened])
    expect(document.querySelector('.sh-keyword')?.textContent).toBe('zap')
    expect(document.querySelector<HTMLElement>('[data-line]')?.textContent).toContain('zap x')
  })

  it('without a git header it anchors to the file being viewed', () => {
    document.body.innerHTML = loadLines().renderLines([line('added', null, 3, 'x', '')], 'otro.ts')

    expect(document.querySelector<HTMLElement>('[data-line]')?.dataset.file).toBe('otro.ts')
  })

  it('asks the daemon for the lines with the diff it already has', async () => {
    const spy = fetchSpy({ json: () => Promise.resolve(LINES) })
    const lines = await loadLines().fetchDiffLines('el diff')

    expect(spy).toHaveBeenCalledWith('/api/review/diff/lines?token=t', { method: 'POST', body: 'el diff' })
    expect(lines).toEqual(LINES)
  })
})

describe('the phone file list', () => {
  function loadRunWithFiles() {
    return loadRun() as unknown as {
      filterFiles: (files: Array<{ status?: string; path?: string }>, filter: string, search: string) => Promise<unknown>
      isViewed: (path: string) => boolean
      reviewViewed: string[]
    }
  }

  it('asks the daemon what each filter shows, the rule of the other two clients', async () => {
    const client = loadRunWithFiles()
    const answer = { shown: [1], counts: { all: 2, added: 0, modified: 1, deleted: 1, commented: 0 }, filter: 'M' }
    const fetchMock = vi.fn(async () => new Response(JSON.stringify(answer)))
    vi.stubGlobal('fetch', fetchMock)

    expect(await client.filterFiles([{ status: 'D', path: 'a.ts' }, { status: 'R100', path: 'b.ts' }], 'M', 'b')).toEqual(answer)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toContain('/api/review/file_filter')
    // The search goes too: the counts are over what it finds, as in the other two.
    expect(JSON.parse(String(init.body))).toEqual({ files: [{ status: 'D', path: 'a.ts' }, { status: 'R100', path: 'b.ts' }], filter: 'M', search: 'b' })
  })

  it('knows which files are already reviewed', () => {
    const client = loadRunWithFiles()
    client.reviewViewed = ['src/a.ts']

    expect(client.isViewed('src/a.ts')).toBe(true)
    expect(client.isViewed('src/b.ts')).toBe(false)
  })
})

describe('opening with a profile from the phone', () => {
  it('sends the chosen profile, not the shell', () => {
    const client = loadTerminal() as unknown as {
      newTerminalUrl: (cwd: string | null, profile?: string | null) => string
    }

    // The shell comes from the saved profile, in the daemon: if it travelled over
    // the network, opening a terminal would mean asking to run anything at all.
    expect(client.newTerminalUrl('/repo', 'perfil-1'))
      .toBe('/api/terminals?token=t&cwd=%2Frepo&profile=perfil-1')
  })

  it('without a profile, the daemon opens with the usual shell', () => {
    const client = loadTerminal() as unknown as {
      newTerminalUrl: (cwd: string | null, profile?: string | null) => string
    }

    expect(client.newTerminalUrl('/repo', null)).toBe('/api/terminals?token=t&cwd=%2Frepo')
  })
})

describe('the phone two-column diff', () => {
  type Line = { kind: string, file: string, oldNo: number | null, newNo: number | null, text: string }
  const line = (kind: string, oldNo: number | null, newNo: number | null, text: string, file = 'src/a.ts'): Line =>
    ({ kind, file, oldNo, newNo, text })
  const same = (l: Line) => ({ left: l, right: l })
  // What the daemon answers (`bento_review::diff_lines::split_rows`).
  const ROWS = [
    same(line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts')),
    same(line('hunk', null, null, '@@ -10,2 +10,3 @@')),
    same(line('context', 10, 10, 'contexto')),
    { left: line('removed', 11, null, 'lo viejo'), right: line('added', null, 11, 'lo nuevo') },
    { left: null, right: line('added', null, 12, 'otra <b>') },
  ]

  function loadSplit() {
    return load() as unknown as {
      renderSplitRows: (rows: unknown[], path?: string) => string
      fetchSplitRows: (text: string) => Promise<unknown[]>
    }
  }

  it('numbers each side with what the daemon sends and anchors comments to the new file', () => {
    document.body.innerHTML = loadSplit().renderSplitRows(ROWS)

    const rows = document.querySelectorAll('.split-row')
    expect(rows).toHaveLength(3)
    expect(rows[1].querySelector('.split-del .dl-no')?.textContent).toBe('11')
    expect(rows[1].querySelector('.split-add')?.getAttribute('data-line')).toBe('11')
    expect(rows[1].querySelector('.split-add')?.getAttribute('data-file')).toBe('src/a.ts')
    expect(rows[2].querySelector('.split-left.split-empty')).not.toBeNull()
    expect(rows[2].textContent).toContain('otra <b>')
    expect(document.querySelector('.dl-hdr')?.textContent).toContain('diff --git')
  })

  it('without a git header it anchors to the file being viewed', () => {
    const rows = [{ left: null, right: line('added', null, 3, 'x', '') }]
    document.body.innerHTML = loadSplit().renderSplitRows(rows, 'otro.ts')

    expect(document.querySelector('.split-add')?.getAttribute('data-file')).toBe('otro.ts')
  })

  it('asks the daemon for the rows with the diff it already has', async () => {
    const spy = fetchSpy({ json: () => Promise.resolve(ROWS) })
    const rows = await loadSplit().fetchSplitRows('el diff')

    expect(spy).toHaveBeenCalledWith('/api/review/diff/split?token=t', { method: 'POST', body: 'el diff' })
    expect(rows).toEqual(ROWS)
  })

  // Picking another project left the running review streaming over the new
  // one's report, and its questions went to the old run. Only the following
  // stops: the review is the daemon's and goes on.
  it('stops following the review and question when another project is picked', () => {
    const client = loadProject()
    const stopReview = vi.fn()
    const stopFollowing = vi.fn()
    vi.stubGlobal('stopReview', stopReview)
    vi.stubGlobal('stopFollowing', stopFollowing)
    const review = { close: vi.fn() }
    const question = { close: vi.fn() }
    const globals = globalThis as unknown as { reviewSse: unknown; askSse: unknown }
    globals.reviewSse = review
    globals.askSse = question

    client.leaveRunningWork()

    expect(stopFollowing).toHaveBeenCalledOnce()
    expect(stopReview).not.toHaveBeenCalled()
    expect(question.close).toHaveBeenCalledOnce()
    expect(globals.askSse).toBeNull()
  })

  describe('the project to review', () => {
    // It listed the folders of the open terminals; Tasks lists the projects
    // registered in the core, and Review now offers the same ones.
    const projects = [
      { repo: '/r/deitu', name: 'deitu', tasks: [] },
      { repo: '/r/ivozprovider', name: 'ivozprovider', tasks: [] },
    ]

    beforeEach(() => {
      vi.stubGlobal('localStorage', (() => {
        const kept = new Map<string, string>()
        return { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => { kept.set(key, value) }, removeItem: (key: string) => { kept.delete(key) } }
      })())
      document.body.innerHTML = '<select id="rv-project"></select><input id="rv-base"><input id="rv-files-base">'
    })

    it('offers the projects Tasks lists', async () => {
      const client = loadProject()
      const spy = fetchSpy({ json: () => Promise.resolve(projects) })
      await client.loadProjects()
      expect(spy).toHaveBeenCalledWith('/api/tasks?token=t')
      const options = [...(document.getElementById('rv-project') as HTMLSelectElement).options].map(option => [option.value, option.textContent])
      expect(options).toEqual([['/r/deitu', 'deitu'], ['/r/ivozprovider', 'ivozprovider']])
    })

    it('starts on the project picked last', async () => {
      const client = loadProject()
      localStorage.setItem('bento.review.project', '/r/ivozprovider')
      fetchSpy({ json: () => Promise.resolve(projects) })
      await client.loadProjects()
      expect((document.getElementById('rv-project') as HTMLSelectElement).value).toBe('/r/ivozprovider')
    })

    it('remembers the project picked', () => {
      const client = loadProject()
      vi.stubGlobal('loadBranches', vi.fn())
      fetchSpy({ json: () => Promise.resolve('main') })
      const select = document.getElementById('rv-project') as HTMLSelectElement
      select.innerHTML = '<option value="/r/deitu">deitu</option>'
      select.value = '/r/deitu'
      // The rest of the screen is not on this page: only what is kept matters.
      try { client.onProjectChange() } catch { /* the screen's other parts */ }
      expect(localStorage.getItem('bento.review.project')).toBe('/r/deitu')
    })

    // The bottom bar offers the project's branches and open PRs to review.
    it("a project picked loads what of it there is to review", () => {
      const client = loadProject()
      vi.stubGlobal('loadBranches', vi.fn())
      const loadTargets = vi.fn()
      vi.stubGlobal('loadTargets', loadTargets)
      vi.stubGlobal('forgetRuns', vi.fn())
      vi.stubGlobal('askSse', null)
      fetchSpy({ json: () => Promise.resolve('main') })
      const select = document.getElementById('rv-project') as HTMLSelectElement
      select.innerHTML = '<option value="/r/deitu">deitu</option>'
      select.value = '/r/deitu'
      try { client.onProjectChange() } catch { /* the screen's other parts */ }
      expect(loadTargets).toHaveBeenCalledWith('/r/deitu')
    })
  })
})
