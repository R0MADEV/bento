import { invoke } from '@tauri-apps/api/core'
import { icon } from '../../ui/helpers/icons'
import { reviewT } from './i18n'
import { t as i18nT } from '../../i18n'
import { agentLabel, type AgentType } from '../../core/ai/config'
import type { MultiAgentReviewRun } from '../../core/ai/techReview'
import { buildReviewDocument, buildReviewOverview, resolveReviewFollowUpSession, type FollowUpSession } from './reviewDocument'
import { followReviewOnEngine } from './reviewEngineRun'
import { terminalOf, type ShownRun, type StartedRun } from './reviewRuns'
import type { TerminalReport } from './reviewTerminalReport'
import { askAboutReview } from '../../ui/askAi'
import { techReviewConversationKey } from '../../core/ai/chatHistory'
import { renderMarkdown } from '../../core/notes/renderMarkdown'
import type { ReviewChangeFile } from './reviewFormat'
import { createTailPainter } from '../../ui/helpers/tailPainter'

export interface ReviewAiRunDom {
  aiReviewBtn: HTMLButtonElement
  reviewCompareAgentsToggle: HTMLInputElement
  reviewDrawer: HTMLElement
  reviewDrawerMeta: HTMLElement
  reviewDrawerBody: HTMLElement
  diffView: HTMLElement
}

export interface ReviewAiRunState {
  getRepoPath: () => string
  getSelectedBranch: () => string
  getBaseBranch: () => string
  getLastFiles: () => ReviewChangeFile[]
  getCurrentPrNumber: () => number | null
  getCurrentPrTitle: () => string
  getCurrentPrBody: () => string
  selectedReviewAgents: () => AgentType[]
  showReviewDrawer: () => void
  /** The daemon took the review on: the list marks it as the one shown. */
  onStarted?: (runId: string) => void
  /** Shows the terminal a review is done in, in its task's dock. */
  showTerminal?: (task: string, ptyId: string | null) => void
  /** The report of a review done in a terminal, above that terminal; null hides it. */
  showTerminalReport?: (report: TerminalReport | null) => void
  mkIconBtn: (cls: string, title: string, ic: string) => HTMLButtonElement
}

export interface ReviewAiRun {
  handleAiReviewClick: () => Promise<void>
  /** Shows a review the daemon runs or ran, following it while it runs. */
  showRun: (run: ShownRun) => void
  /** Leaves the review shown: it carries on in the daemon. */
  dispose: () => void
}

export function buildReviewAiRun(dom: ReviewAiRunDom, state: ReviewAiRunState): ReviewAiRun {
  const { aiReviewBtn, reviewCompareAgentsToggle, reviewDrawer, reviewDrawerMeta, reviewDrawerBody, diffView } = dom

  // Optional author context typed before a review (what the branch does / what to
  // focus on), injected into the review prompt. The daemon keeps it per branch
  // when the review runs (`bento_review::author_context`), for every client.
  const legacyContextKey = (): string => `bento.review.context:${state.getRepoPath()}:${state.getSelectedBranch()}`
  const keptContext = async (): Promise<string> => {
    const kept = await invoke<string>('review_context_get', { cwd: state.getRepoPath(), branch: state.getSelectedBranch() }).catch(() => '')
    // What this window remembered on its own, until a review hands it over.
    return kept || localStorage.getItem(legacyContextKey()) || ''
  }
  let pendingReviewContext: string | null = null
  const showReviewContextForm = async (): Promise<void> => {
    const value = await keptContext()
    const form = document.createElement('div')
    form.className = 'review-context-form'
    const label = Object.assign(document.createElement('label'), { className: 'review-context-label', textContent: reviewT('contextLabel') })
    const ta = Object.assign(document.createElement('textarea'), {
      className: 'review-context-input',
      value,
      placeholder: reviewT('contextPlaceholder'),
    })
    const runBtn = Object.assign(document.createElement('button'), { className: 'review-context-run', textContent: reviewT('review') })
    runBtn.addEventListener('click', () => {
      localStorage.removeItem(legacyContextKey())
      pendingReviewContext = ta.value.trim()
      aiReviewBtn.click()
    })
    const actions = Object.assign(document.createElement('div'), { className: 'review-context-actions' })
    actions.append(runBtn)
    form.append(label, ta, actions)
    reviewDrawerMeta.textContent = ''
    reviewDrawerBody.replaceChildren(form)
    state.showReviewDrawer()
    ta.focus()
  }

  const handleAiReviewClick = async (): Promise<void> => {
    const showReviewError = (message: string): void => {
      console.error('[AI Review]', message)
      const error = Object.assign(document.createElement('div'), { className: 'review-error', textContent: message })
      if (reviewDrawer.classList.contains('visible')) {
        reviewDrawerBody.replaceChildren(error)
        error.scrollIntoView({ block: 'start', behavior: 'smooth' })
        return
      }
      diffView.prepend(error)
      error.scrollIntoView({ block: 'start', behavior: 'smooth' })
    }
    const repoPath = state.getRepoPath()
    const selectedBranch = state.getSelectedBranch()
    const lastFiles = state.getLastFiles()
    if (!repoPath) { showReviewError('Open a repository first'); return }
    if (!selectedBranch) { showReviewError('Select a branch first'); return }
    if (!lastFiles.length) { showReviewError('There are no changes to review'); return }
    const reviewAgents = state.selectedReviewAgents()
    if (reviewCompareAgentsToggle.checked && reviewAgents.length < 2) {
      showReviewError(i18nT('common.reviewSelectAnotherAgent'))
      return
    }
    // First click shows the optional context form; its "Review" button re-triggers this
    // with the context set. Reset after reading so the next review asks again.
    if (pendingReviewContext === null) { await showReviewContextForm(); return }
    const reviewContext = pendingReviewContext
    pendingReviewContext = null
    const reviewRepoPath = repoPath
    const reviewBranch = selectedBranch
    const reviewBaseBranch = state.getBaseBranch()
    const reviewOverview = await buildReviewOverview({
      branch: reviewBranch,
      base: reviewBaseBranch,
      prNumber: state.getCurrentPrNumber(),
      prTitle: state.getCurrentPrTitle(),
      prBody: state.getCurrentPrBody(),
      authorContext: reviewContext,
      files: lastFiles.map(file => ({ state: file.state, file: file.file, additions: file.additions, deletions: file.deletions })),
    })
    // The daemon runs it and decides whether it is the same as one already
    // running; this only shows the one it answers with.
    const reviewedBranch = reviewBranch === reviewBaseBranch ? null : reviewBranch
    let started: StartedRun
    try {
      started = await invoke<StartedRun>('review_start', {
        cwd: reviewRepoPath,
        base: reviewBaseBranch,
        branch: reviewedBranch,
        agents: reviewAgents,
        // Carries the PR number, title and body alongside the author's
        // note — the engine only sees the diff, so this is the only way
        // any of it reaches the prompt.
        context: reviewOverview,
        // In terminals of the branch's task: the agent stays there to be
        // talked to, and asked to fix what it found.
        inTerminal: true,
      })
    } catch (error) {
      reviewDrawerBody.replaceChildren(); state.showReviewDrawer(); showReviewError(String(error))
      return
    }
    if (started.error) {
      reviewDrawerBody.replaceChildren(); state.showReviewDrawer(); showReviewError(started.error)
      return
    }
    state.onStarted?.(started.run_id)
    const place = terminalOf(started)
    if (place) state.showTerminal?.(place.task, place.ptyId)
    // In a terminal when the daemon opened one for it, as it says.
    showRun({ id: started.run_id, branch: reviewedBranch, base: reviewBaseBranch, agents: reviewAgents.join(','), in_terminal: place !== null })
  }

  // The review shown, and how to leave it: picking another or closing the
  // panel only stops following it, the daemon carries on with it.
  let shown: { leave: () => void } | null = null

  const showFollowError = (message: string, inTerminal = false): void => {
    console.error('[AI Review]', message)
    if (inTerminal) {
      state.showTerminalReport?.({ status: message })
      return
    }
    const error = Object.assign(document.createElement('div'), { className: 'review-error', textContent: message })
    reviewDrawerBody.replaceChildren(error)
    state.showReviewDrawer()
  }

  const showRun = (run: ShownRun): void => {
    shown?.leave()
    const mine = { leave: (): void => {} }
    shown = mine
    void follow(run, () => shown === mine, leave => { mine.leave = leave })
  }

  const follow = async (run: ShownRun, isShown: () => boolean, onLeave: (leave: () => void) => void): Promise<void> => {
    const reviewRepoPath = state.getRepoPath()
    const reviewBaseBranch = run.base
    const reviewBranch = run.branch ?? run.base
    const named = run.agents.split(',').filter(Boolean) as AgentType[]
    const reviewAgents = named.length ? named : state.selectedReviewAgents()
    const reviewAgent = reviewAgents.at(-1) ?? reviewAgents[0]
    const reviewConversationKey = techReviewConversationKey(reviewRepoPath, reviewBranch)
    const reviewProjectName = reviewRepoPath.replace(/\\/g, '/').replace(/\/$/, '').split('/').pop() ?? reviewRepoPath

    // Progress box visible from the start
    const progressBox = document.createElement('div')
    progressBox.className = 'review-ai-progress'
    const progressHeader = document.createElement('div')
    progressHeader.className = 'review-ai-progress-header'
    const progressStatus = Object.assign(document.createElement('span'), { className: 'review-ai-progress-status', textContent: reviewT('preparingReview') })
    const progressMeta = Object.assign(document.createElement('span'), { className: 'review-ai-progress-meta' })
    const stopReviewBtn = Object.assign(document.createElement('button'), {
      className: 'review-ai-stop-btn',
      textContent: reviewT('stop'),
      disabled: true,
    })
    const progressStream = Object.assign(document.createElement('pre'), { className: 'review-ai-progress-stream' })
    const appendProgress = createTailPainter(progressStream, 40_000)
    const progressToggleBtn = state.mkIconBtn('review-ai-toggle-btn', 'Ocultar/mostrar la salida del agente', 'chevron-up')
    progressToggleBtn.addEventListener('click', () => {
      const collapsed = progressStream.classList.toggle('collapsed')
      progressToggleBtn.innerHTML = icon(collapsed ? 'chevron-down' : 'chevron-up')
    })
    progressHeader.append(progressStatus, progressMeta, progressToggleBtn, stopReviewBtn)
    progressBox.append(progressHeader, progressStream)
    // One done in a terminal reports above that terminal: the center keeps
    // the files under review, and the conversation is in the terminal.
    const inTerminal = run.in_terminal === true
    if (inTerminal) {
      state.showTerminalReport?.({ status: reviewT('reviewingInTerminal'), meta: reviewBranch })
    } else {
      state.showTerminalReport?.(null)
      reviewDrawerMeta.textContent = ''
      reviewDrawerBody.replaceChildren(progressBox)
      state.showReviewDrawer()
    }

    const startedAt = Date.now()
    const timer = setInterval(() => {
      const secs = Math.floor((Date.now() - startedAt) / 1000)
      const chars = progressStream.textContent?.length ?? 0
      progressMeta.textContent = chars ? reviewT('progressMeta', { chars, seconds: secs }) : `${secs}s`
    }, 500)
    let reviewStopped = false
    // Set while it is followed so Stop can reach the agents in the daemon.
    let cancelEngineRun: (() => void) | null = null
    stopReviewBtn.addEventListener('click', () => {
      if (reviewStopped || !cancelEngineRun) return
      reviewStopped = true
      stopReviewBtn.disabled = true
      progressStatus.textContent = reviewT('stoppingReview')
      // Reaches the agents in the daemon, not just this listener: they are
      // minutes long and billable.
      cancelEngineRun()
    })

    // The daemon names the run and files its document; the follow-up chat
    // asks about that one.
    let reviewRunId: string | undefined = run.id
    const showResult = (content: string, reviewCommit: string, followUpSession: FollowUpSession): void => {
      // The session's agent comes as text from Rust; here it only counts if it's
      // one the UI knows how to paint.
      const sessionAgent = followUpSession.sessionAgent as AgentType | null
      const meta = `${reviewBranch} · ${reviewCommit.slice(0, 7)}`
      if (inTerminal) {
        state.showTerminalReport?.({ content, meta, runId: run.id })
        return
      }
      reviewDrawerMeta.textContent = meta
      reviewDrawerBody.replaceChildren(Object.assign(document.createElement('div'), {
        className: 'review-drawer-result',
        innerHTML: renderMarkdown(content),
      }))
      state.showReviewDrawer()
      askAboutReview({
        content,
        repoPath: reviewRepoPath,
        agent: sessionAgent ?? reviewAgent,
        key: reviewConversationKey,
        title: `${reviewProjectName} · ${reviewBranch}`,
        branch: reviewBranch,
        runId: reviewRunId,
      }, { open: false })
    }
    let reviewCommit = ''
    // Declared outside the try so the catch can salvage whatever completed.
    const reviewRuns: MultiAgentReviewRun[] = []
    // In-flight batches of the current agent, used to salvage a crash that
    // happens before any consolidated run lands in reviewRuns.
    let lastBatchRuns: MultiAgentReviewRun[] = []
    const reviewMeta = () => ({
      branch: reviewBranch,
      base: reviewBaseBranch,
      commit: reviewCommit,
      compareAgents: reviewAgents.length > 1,
      fallbackAgentLabel: agentLabel(reviewAgent),
    })
    const outputRuns = (): MultiAgentReviewRun[] => (reviewRuns.length ? reviewRuns : lastBatchRuns)
    // The document the engine built and the daemon filed: the one every client
    // reopens. Built here only when the engine sent none.
    let engineDocument: string | null = null
    const documentOf = async (runs: MultiAgentReviewRun[]): Promise<string> =>
      engineDocument ?? await buildReviewDocument(reviewMeta(), runs)
    try {
      // Only the sha, for the drawer's heading and a document built here.
      reviewCommit = await invoke<string>('git_rev_parse', {
        path: reviewRepoPath,
        reference: reviewBranch,
      }).catch(() => '')
      // Another was picked while this one asked: following it now would
      // leave a stream nobody can leave.
      if (!isShown()) return
      // One done in terminals is there, with the person: the drawer only
      // waits for its report, and says so.
      progressStatus.textContent = run.in_terminal
        ? reviewT('reviewingInTerminal')
        : reviewT('reviewingWithAgents', { count: reviewAgents.length })
      const engineRun = followReviewOnEngine(
        { runId: run.id, agents: reviewAgents },
        {
          // Kept per stage, so a failure halfway still shows what was in.
          onRun: (_run, runs) => { lastBatchRuns = runs },
          onRunId: runId => { reviewRunId = runId },
          onDocument: document => { engineDocument = document },
          onStatus: text => { progressStatus.textContent = text },
          // What the agent is looking at, as the progress line.
          onTool: tool => { progressStatus.textContent = tool.slice(0, 1_000) },
          onChunk: appendProgress,
        },
      )
      onLeave(engineRun.leave)
      // Stop now reaches the agents themselves, not just this listener.
      cancelEngineRun = engineRun.cancel
      stopReviewBtn.disabled = false
      try {
        reviewRuns.push(...(await engineRun.done))
      } finally {
        cancelEngineRun = null
        stopReviewBtn.disabled = true
      }
      lastBatchRuns = reviewRuns
      // Another review was picked meanwhile: the drawer is that one's.
      if (!isShown()) return

      if (reviewStopped) throw new Error('Review stopped')
      const successfulRuns = reviewRuns.filter(run => run.report)
      // A finished review replays its document alone: that is the report.
      if (!successfulRuns.length && engineDocument === null) {
        // The daemon names why each agent failed — not installed, timed out,
        // answered nothing. Dropping those left "no valid responses", which is
        // the one thing the reader could already see.
        const errors: string[] = []
        for (const run of reviewRuns) {
          if (!run.error) continue
          errors.push(run.error)
        }
        const reasons = errors.join(' · ')
        throw new Error(reasons || reviewT('runNoReport'))
      }

      const [content, followUpSession] = await Promise.all([
        documentOf(reviewRuns),
        resolveReviewFollowUpSession(reviewRuns, reviewRuns.length),
      ])
      showResult(content, reviewCommit, followUpSession)
    } catch (error) {
      if (!isShown()) return
      // Never discard completed findings on failure/stop: render what we have
      // and show the error as a note, instead of wiping the drawer.
      const salvaged = outputRuns().filter(run => run.report)
      if (salvaged.length || engineDocument !== null) {
        const [content, followUpSession] = await Promise.all([
          documentOf(salvaged),
          resolveReviewFollowUpSession(salvaged, salvaged.length),
        ])
        showResult(content, reviewCommit, followUpSession)
        if (inTerminal) return
        const note = Object.assign(document.createElement('div'), { className: 'review-error', textContent: reviewT('incompleteReview', { error: String(error) }) })
        reviewDrawerBody.prepend(note)
        note.scrollIntoView({ block: 'start', behavior: 'smooth' })
      } else {
        showFollowError(String(error), inTerminal)
      }
    } finally {
      clearInterval(timer)
      if (isShown() && !reviewStopped) reviewDrawerMeta.textContent = reviewDrawerMeta.textContent || reviewT('title')
    }
  }

  const dispose = (): void => {
    shown?.leave()
    shown = null
  }

  return { handleAiReviewClick, showRun, dispose }
}
