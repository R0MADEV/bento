// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown),
  askAboutReview: vi.fn(),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    listeners.set(name, handler)
    return () => listeners.delete(name)
  },
}))
vi.mock('../../../src/ui/askAi', () => ({ askAboutReview: mocks.askAboutReview }))

import { buildReviewAiRun, type ReviewAiRunState } from '../../../src/panels/review/reviewAiRun'
import { forgetReviewReport } from '../../../src/panels/review/reviewRuns'
import type { ReviewChangeFile } from '../../../src/panels/review/reviewFormat'
import type { AgentType } from '../../../src/core/ai/config'
import { techReviewCheckpointKey } from '../../../src/core/ai/chatHistory'

function setup() {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'en')
  mocks.invoke.mockReset()
  listeners.clear()
  mocks.askAboutReview.mockReset()
}

function makeDom() {
  return {
    aiReviewBtn: document.createElement('button') as HTMLButtonElement,
    reviewCompareAgentsToggle: Object.assign(document.createElement('input'), { type: 'checkbox' }) as HTMLInputElement,
    reviewDrawer: document.createElement('aside'),
    reviewDrawerMeta: document.createElement('span'),
    reviewDrawerBody: document.createElement('div'),
    diffView: document.createElement('div'),
  }
}

const SAMPLE_FILE: ReviewChangeFile = {
  file: 'src/a.ts', additions: 1, deletions: 1, state: 'M',
  chunk: 'diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1 +1 @@\n-old\n+new\n',
} as ReviewChangeFile

interface Data {
  repoPath: string
  selectedBranch: string
  baseBranch: string
  lastFiles: ReviewChangeFile[]
  currentPrNumber: number | null
  currentPrTitle: string
  currentPrBody: string
  agents: AgentType[]
}

interface Harness {
  dom: ReturnType<typeof makeDom>
  data: Data
  state: ReviewAiRunState
  showReviewDrawer: ReturnType<typeof vi.fn>
}

function makeHarness(overrides: Partial<Data> = {}): Harness {
  const dom = makeDom()
  const data: Data = {
    repoPath: '/repo',
    selectedBranch: 'origin/feat',
    baseBranch: 'origin/main',
    lastFiles: [SAMPLE_FILE],
    currentPrNumber: null,
    currentPrTitle: '',
    currentPrBody: '',
    agents: ['claude'],
    ...overrides,
  }
  const showReviewDrawer = vi.fn(() => { dom.reviewDrawer.classList.add('visible'); dom.reviewDrawer.classList.remove('hidden') })
  const state: ReviewAiRunState = {
    getRepoPath: () => data.repoPath,
    getSelectedBranch: () => data.selectedBranch,
    getBaseBranch: () => data.baseBranch,
    getLastFiles: () => data.lastFiles,
    getCurrentPrNumber: () => data.currentPrNumber,
    getCurrentPrTitle: () => data.currentPrTitle,
    getCurrentPrBody: () => data.currentPrBody,
    selectedReviewAgents: () => data.agents,
    showReviewDrawer,
    mkIconBtn: (cls, title) => Object.assign(document.createElement('button'), { className: cls, title }),
  }
  return { dom, data, state, showReviewDrawer }
}

const CHECKPOINT_COMMANDS = ['review_checkpoint_get']

interface FakeRun { label: string; agent?: string | null; sessionId?: string | null; report?: string | null; error?: string | null }

// The review format lives in Rust (`bento_review::report`); this mimics just
// enough of it for the panel flow to stay testable without a backend.
function fakeReportCommand(cmd: string, args: Record<string, unknown> | undefined): unknown {
  if (cmd === 'review_build_overview') return 'OVERVIEW'
  if (cmd === 'review_is_retryable') return false
  if (cmd === 'review_build_document') {
    const runs = (args?.runs ?? []) as FakeRun[]
    return runs.map(run => (run.error ? `⚠️ ${run.error}` : run.report ?? '')).join('\n\n')
  }
  if (cmd === 'review_follow_up_session') {
    const runs = (args?.runs ?? []) as FakeRun[]
    const scoped = runs.slice(0, (args?.count as number) ?? runs.length).reverse()
    const found = scoped.find(run => run.sessionId)
    return { sessionId: found?.sessionId ?? null, sessionAgent: found?.agent ?? null }
  }
  return undefined
}

/// Handlers registered by `runReviewOnEngine`, keyed by event name. The real
/// backend emits these; the tests play them by hand.
const listeners = new Map<string, (event: { payload: unknown }) => void>()

/// Emits one engine event to whoever is listening for it.
function emitReview(id: string, kind: string, payload: unknown) {
  listeners.get(`review://${kind}:${id}`)?.({ payload })
}

/// The id `runReviewOnEngine` generated for the run in flight, taken from the
/// listeners it registered — the panel builds it from the commit and the clock.
function currentRunId(): string {
  // "review://batch:<id>" — the id is after the LAST colon; the scheme's own
  // colon comes first and slicing there yielded "//batch:<id>".
  const name = [...listeners.keys()][0] ?? ''
  return name.slice(name.lastIndexOf(':') + 1)
}

/// Stands in for the Rust command: replays a whole review as the engine would
/// report it, one stage per agent plus the verification when there are two.
function engineRun(reports: string[], options: { fail?: string; tools?: string[]; runId?: string; document?: string } = {}) {
  return async () => {
    await Promise.resolve()
    const id = currentRunId()
    if (options.runId) emitReview(id, 'run', { runId: options.runId })
    for (const tool of options.tools ?? []) emitReview(id, 'tool', { tool })
    reports.forEach((report, index) => {
      emitReview(id, 'batch', { index: index + 1, total: reports.length, label: `Agente ${index + 1}/${reports.length}` })
      emitReview(id, 'chunk', { text: report })
    })
    if (reports.length >= 2) {
      emitReview(id, 'synthesis', {})
      emitReview(id, 'chunk', { text: 'consolidado' })
    }
    emitReview(id, 'session', { agent: 'claude', sessionId: 'sess-1' })
    if (options.document) emitReview(id, 'document', { document: options.document })
    if (options.fail) emitReview(id, 'error', { message: options.fail })
    emitReview(id, 'done', {})
  }
}

/// Following, leaving and stopping a review the daemon runs.
const RUN_COMMANDS = ['review_follow', 'review_unfollow', 'review_cancel']

const REPORT_COMMANDS = ['review_build_overview', 'review_build_document', 'review_follow_up_session', 'review_is_retryable']

function mockInvoke(map: Record<string, unknown>) {
  mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (CHECKPOINT_COMMANDS.includes(cmd)) return null
    if (REPORT_COMMANDS.includes(cmd)) return fakeReportCommand(cmd, args as Record<string, unknown> | undefined)
    if (cmd === 'review_start') return map.review_start ?? { run_id: 'r-1', fresh: true }
    if (RUN_COMMANDS.includes(cmd)) return undefined
    if (cmd in map) return map[cmd]
    throw new Error(`unmocked invoke: ${cmd}`)
  })
}

// Wires aiReviewBtn.click() -> handleAiReviewClick, exactly like ReviewPanel.ts does,
// so the context-form's self-retrigger ("Revisar" clicks aiReviewBtn) works in isolation.
function makeLoader(h: Harness) {
  const loader = buildReviewAiRun(h.dom, h.state)
  h.dom.aiReviewBtn.addEventListener('click', () => { void loader.handleAiReviewClick() })
  return loader
}

describe('handleAiReviewClick guards', () => {
  it('shows an error and does nothing when there is no repo', async () => {
    setup()
    const h = makeHarness({ repoPath: '' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    expect(h.dom.diffView.querySelector('.review-error')?.textContent).toContain('Open a repository')
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('shows an error and does nothing when there is no selected branch', async () => {
    setup()
    const h = makeHarness({ selectedBranch: '' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    expect(h.dom.diffView.querySelector('.review-error')?.textContent).toContain('Select a branch')
  })

  it('shows an error and does nothing when there are no changed files', async () => {
    setup()
    const h = makeHarness({ lastFiles: [] })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    expect(h.dom.diffView.querySelector('.review-error')?.textContent).toContain('no changes')
  })

  it('says it in the language of the app', async () => {
    setup()
    localStorage.setItem('bento.locale', 'es')
    const h = makeHarness({ repoPath: '' })
    await makeLoader(h).handleAiReviewClick()
    expect(h.dom.diffView.querySelector('.review-error')?.textContent).toBe('Abre un repositorio primero')
  })

  it('requires at least two agents when compare mode is on', async () => {
    setup()
    const h = makeHarness({ agents: ['claude'] })
    h.dom.reviewCompareAgentsToggle.checked = true
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(h.dom.diffView.querySelector('.review-error')).toBeTruthy()
  })
})

describe('review context form', () => {
  it('shows the context form on first click without starting a run', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ review_context_get: '' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    expect(h.dom.reviewDrawerBody.querySelector('.review-context-form')).toBeTruthy()
    expect(h.showReviewDrawer).toHaveBeenCalled()
    expect(mocks.invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['review_context_get'])
  })

  it('opens with what was last said about the branch, from any client', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ review_context_get: 'look at the rebase' })
    await makeLoader(h).handleAiReviewClick()
    expect(mocks.invoke).toHaveBeenCalledWith('review_context_get', { cwd: '/repo', branch: 'origin/feat' })
    expect(h.dom.reviewDrawerBody.querySelector<HTMLTextAreaElement>('.review-context-input')!.value).toBe('look at the rebase')
  })

  it('offers what this window remembered on its own until the core has something', async () => {
    setup()
    const h = makeHarness()
    localStorage.setItem('bento.review.context:/repo:origin/feat', 'from before')
    mockInvoke({ review_context_get: '' })
    await makeLoader(h).handleAiReviewClick()
    expect(h.dom.reviewDrawerBody.querySelector<HTMLTextAreaElement>('.review-context-input')!.value).toBe('from before')
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    expect(localStorage.getItem('bento.review.context:/repo:origin/feat')).toBeNull()
  })
})

describe('happy path', () => {
  it('does not build a worktree of its own for the engine to ignore', async () => {
    // The engine prepares its own and reviews there. The panel set up another,
    // snapshotted it before and after (with nobody touching it, so the "the repo
    // changed" warning could never fire) and deleted it on exit. A worktree
    // created and destroyed per review just to get a sha.
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234567890' })
    const runEngine = engineRun(['All good.'])
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeTruthy())

    const called = mocks.invoke.mock.calls.map(([cmd]) => cmd)
    expect(called).not.toContain('review_branch_context_prepare')
    expect(called).not.toContain('review_branch_context_release')
    expect(called).not.toContain('review_snapshot')
  })

  it('says why the review failed instead of just that it did', async () => {
    // The daemon names the reason — the agent is not installed, it timed out,
    // it answered nothing. Swallowing it left "No valid review responses",
    // which is the one thing the reader already knew.
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const runEngine = engineRun([], { fail: 'claude no está instalado' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()

    await vi.waitFor(() =>
      expect(h.dom.reviewDrawerBody.textContent).toContain('claude no está instalado'))
  })

  it('opens the follow-up chat on the run the daemon filed', async () => {
    // The questions go to the daemon about this review (`review.ask`), so the
    // chat has to name the run it is about, not just the branch.
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const runEngine = engineRun(['All good.'], { runId: 'run-42' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(mocks.askAboutReview).toHaveBeenCalled())

    expect(mocks.askAboutReview.mock.calls[0][0]).toMatchObject({
      repoPath: h.data.repoPath,
      branch: h.data.selectedBranch,
      runId: 'run-42',
    })
  })

  it('runs a single-agent review end to end and shows the result', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const runEngine = engineRun(['All good.'])
    const loader = makeLoader(h)
    await loader.handleAiReviewClick() // shows context form
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeTruthy())
    expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'review_start')).toBe(true)
    expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-1' })
    expect(mocks.askAboutReview).toHaveBeenCalled()
    expect(h.dom.aiReviewBtn.disabled).toBe(false)
    // The daemon files the run, as for every client (`remote::review::filing`):
    // the panel no longer saves a second copy of its own.
    expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'review_checkpoint_save')).toBe(false)
    expect(localStorage.getItem(techReviewCheckpointKey(h.data.repoPath, h.data.selectedBranch))).toBeNull()
  })

  it("shows the engine's document, the one the daemon filed", async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const runEngine = engineRun(['All good.'], { document: '# The filed review' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeTruthy())
    expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')?.textContent).toContain('The filed review')
  })

  it('synthesizes a final report when two agents both succeed', async () => {
    setup()
    const h = makeHarness({ agents: ['claude', 'codex'] })
    h.dom.reviewCompareAgentsToggle.checked = true
    mockInvoke({ git_rev_parse: 'abc1234' })
    const runEngine = engineRun(['informe uno', 'informe dos'])
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeTruthy())
  })
})

describe('failure handling', () => {
  it('shows an error with no salvage when the review cannot even start', async () => {
    setup()
    const h = makeHarness()
    mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (CHECKPOINT_COMMANDS.includes(cmd)) return null
      if (REPORT_COMMANDS.includes(cmd)) return fakeReportCommand(cmd, args as Record<string, unknown> | undefined)
      if (cmd === 'git_rev_parse') return 'abc1234'
      if (cmd === 'review_start') throw new Error('daemon no responde')
      throw new Error(`unmocked: ${cmd}`)
    })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    // An error shows and no report is made up. The daemon's specific reason
    // does not reach this far: the collector stores it as a failed stage and
    // all that is left up here is "there were no valid answers". It is noted
    // in docs/pendiente.md.
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-error')).toBeTruthy())
    expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeFalsy()
    expect(h.dom.aiReviewBtn.disabled).toBe(false)
  })

  it('salvages a completed run when a later step fails', async () => {
    setup()
    const h = makeHarness()
    mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (CHECKPOINT_COMMANDS.includes(cmd)) return null
      if (REPORT_COMMANDS.includes(cmd)) return fakeReportCommand(cmd, args as Record<string, unknown> | undefined)
      if (cmd === 'git_rev_parse') return 'abc1234'
      if (cmd === 'review_start') return { run_id: 'r-1', fresh: true }
      if (RUN_COMMANDS.includes(cmd)) return undefined
      throw new Error(`unmocked: ${cmd}`)
    })
    // The engine delivers and a later step fails: what was already delivered is
    // drawn anyway, with the error as a note, instead of leaving the drawer empty.
    mocks.askAboutReview.mockImplementationOnce(() => { throw new Error('el chat no arrancó') })
    const runEngine = engineRun(['Partial report.'])
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(listeners.size).toBeGreaterThan(0))
    await runEngine()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeTruthy())
    expect(h.dom.reviewDrawerBody.textContent).toContain('Incomplete review')
  })
})

describe('stop button', () => {
  it('cancels the run in the engine, not just the listener', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    const stopBtn = await vi.waitFor(() => {
      const btn = h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-ai-stop-btn')
      expect(btn?.disabled).toBe(false)
      return btn!
    })
    stopBtn.click()
    // `review_cancel` is what reaches the agents; stopping only the listener
    // left them running and billing.
    await vi.waitFor(() => expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'review_cancel')).toBe(true))
    // Cancelling emits `done` too: that is what `engineRun.done` waits on to
    // free the button and release the worktree. This line is not test dressing
    // — the backend once did not emit it on cancel and the panel hung, which
    // this test hid by emitting it itself. Remove it and you test something
    // else.
    emitReview(currentRunId(), 'done', {})
    await vi.waitFor(() => expect(h.dom.aiReviewBtn.disabled).toBe(false))
  })
})

describe('reviews the daemon runs', () => {
  const started = async (h: Harness) => {
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-1' }))
    return loader
  }

  it('asks the daemon to start it with what it compares, and says which one it is', async () => {
    setup()
    const h = makeHarness()
    const onStarted = vi.fn()
    h.state.onStarted = onStarted
    mockInvoke({ git_rev_parse: 'abc1234' })
    await started(h)
    expect(mocks.invoke).toHaveBeenCalledWith('review_start', {
      cwd: '/repo', base: 'origin/main', branch: 'origin/feat', agents: ['claude'], context: 'OVERVIEW', inTerminal: true,
    })
    expect(onStarted).toHaveBeenCalledWith('r-1')
  })

  it('shows the terminal the daemon opened the review in, in its task', async () => {
    setup()
    const h = makeHarness()
    const showTerminal = vi.fn()
    h.state.showTerminal = showTerminal
    mockInvoke({ git_rev_parse: 'abc1234', review_start: { run_id: 'r-1', fresh: true, task: '/repo-feat', terminals: ['pty-review-r-1-0'], error: null } })
    await started(h)
    expect(showTerminal).toHaveBeenCalledWith('/repo-feat', 'pty-review-r-1-0')
  })

  it('says a review in a terminal is being done there, not a made-up parallel count', async () => {
    // It said "Reviewing with 1 agent(s) in parallel…" for minutes after the
    // agent had finished in its terminal: nothing in the drawer was true.
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const showReport = vi.fn()
    h.state.showTerminalReport = showReport
    const loader = makeLoader(h)
    loader.showRun({ id: 'r-9', branch: 'feat/x', base: 'main', agents: 'claude', in_terminal: true })
    await vi.waitFor(() => expect(showReport).toHaveBeenCalled())
    expect(showReport.mock.calls[0][0].status).toContain('terminal')
    expect(h.dom.reviewDrawerBody.textContent).not.toContain('in parallel')
  })

  it('wires a finished review to the chat without opening it', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = makeLoader(h)
    loader.showRun({ id: 'r-5', branch: 'feat/x', base: 'main', agents: 'claude' })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-5' }))
    emitReview('r-5', 'document', { document: '# Informe de r-5' })
    emitReview('r-5', 'done', {})
    await vi.waitFor(() => expect(mocks.askAboutReview).toHaveBeenCalled())
    expect(mocks.askAboutReview.mock.calls[0][1]).toEqual({ open: false })
  })

  it('shows a review done in a terminal above its terminal, not in the drawer, and leaves the chat alone', async () => {
    setup()
    const h = makeHarness()
    const showReport = vi.fn()
    h.state.showTerminalReport = showReport
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = makeLoader(h)
    loader.showRun({ id: 'r-6', branch: 'feat/x', base: 'main', agents: 'claude', in_terminal: true })
    await vi.waitFor(() => expect(showReport).toHaveBeenCalled())
    expect(showReport.mock.calls[0][0]).toMatchObject({ status: expect.stringContaining('terminal') })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-6' }))
    emitReview('r-6', 'document', { document: '# Informe de r-6' })
    emitReview('r-6', 'done', {})
    await vi.waitFor(() => expect(showReport.mock.calls.at(-1)![0]).toMatchObject({ content: '# Informe de r-6' }))
    expect(h.dom.reviewDrawerBody.textContent).not.toContain('Informe de r-6')
    expect(mocks.askAboutReview).not.toHaveBeenCalled()
  })

  it('says why the daemon could not open the review, and follows nothing', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234', review_start: { run_id: 'r-1', fresh: true, task: null, terminals: [], error: 'la rama feat no existe' } })
    const loader = makeLoader(h)
    await loader.handleAiReviewClick()
    h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-context-run')!.click()
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.textContent).toContain('la rama feat no existe'))
    expect(mocks.invoke).not.toHaveBeenCalledWith('review_follow', { id: 'r-1' })
  })

  it('leaves the button free while one runs: another can be launched', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    await started(h)
    expect(h.dom.aiReviewBtn.disabled).toBe(false)
  })

  it('shows a review picked from the list, running or finished', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = makeLoader(h)
    loader.showRun({ id: 'r-9', branch: 'feat/x', base: 'main', agents: 'claude' })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-9' }))
    emitReview('r-9', 'batch', { index: 1, total: 1, agent: 'claude', label: 'Agente 1/1' })
    emitReview('r-9', 'chunk', { text: 'Todo bien.' })
    emitReview('r-9', 'document', { document: '# Informe de r-9' })
    emitReview('r-9', 'done', {})
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')?.textContent).toContain('Informe de r-9'))
  })

  it('a finished review replays only its document, and that is the report', async () => {
    // The daemon drops the text a document stands for: only the markers and
    // the document come back, which is no failure.
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    makeLoader(h).showRun({ id: 'r-8', branch: 'feat/y', base: 'main', agents: 'claude' })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-8' }))
    emitReview('r-8', 'batch', { index: 1, total: 1, agent: 'claude', label: 'Agente 1/1' })
    emitReview('r-8', 'document', { document: '# Ya terminada' })
    emitReview('r-8', 'done', {})
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')?.textContent).toContain('Ya terminada'))
    expect(h.dom.reviewDrawerBody.querySelector('.review-error')).toBeFalsy()
  })

  it('names the button that folds the agent\'s output in the language of the app', async () => {
    setup()
    localStorage.setItem('bento.locale', 'es')
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    makeLoader(h).showRun({ id: 'r-5', branch: 'feat/z', base: 'main', agents: 'claude' })
    expect(h.dom.reviewDrawerBody.querySelector<HTMLButtonElement>('.review-ai-toggle-btn')?.title).toBe('Ocultar o mostrar la salida del agente')
  })

  it('says a report deleted was deleted, not that the review left none', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234', review_forget_report: undefined })
    await forgetReviewReport('r-6')
    makeLoader(h).showRun({ id: 'r-6', branch: 'feat/w', base: 'main', agents: 'claude' })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('review_follow', { id: 'r-6' }))
    emitReview('r-6', 'done', {})
    await vi.waitFor(() => expect(h.dom.reviewDrawerBody.querySelector('.review-error')?.textContent).toBe("This review's report was deleted."))
  })

  it('picking another leaves the one before running', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = await started(h)
    loader.showRun({ id: 'r-9', branch: 'feat/x', base: 'main', agents: 'claude' })
    expect(mocks.invoke).toHaveBeenCalledWith('review_unfollow', { id: 'r-1' })
    expect(mocks.invoke).not.toHaveBeenCalledWith('review_cancel', expect.anything())
    // The one left ends its following; its end must not take the drawer back.
    emitReview('r-1', 'done', {})
    await Promise.resolve()
    expect(h.dom.reviewDrawerBody.querySelector('.review-drawer-result')).toBeFalsy()
  })

  it('closing the panel leaves the review running', async () => {
    setup()
    const h = makeHarness()
    mockInvoke({ git_rev_parse: 'abc1234' })
    const loader = await started(h)
    loader.dispose()
    expect(mocks.invoke).toHaveBeenCalledWith('review_unfollow', { id: 'r-1' })
    expect(mocks.invoke).not.toHaveBeenCalledWith('review_cancel', expect.anything())
  })
})

