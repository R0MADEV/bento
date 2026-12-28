import { invoke } from '@tauri-apps/api/core'
import { reviewT } from './i18n'
import { t as i18nT } from '../../i18n'
import type { AgentType } from '../../core/ai/config'
import { buildReviewOverview } from './reviewDocument'
import { createReviewFollower } from './reviewAiFollow'
import { startReviewRun, type ShownRun, type StartedRun } from './reviewRuns'
import type { TerminalReport } from './reviewTerminalReport'
import type { ReviewChangeFile } from './reviewFormat'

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
  const follow = createReviewFollower(dom, state)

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
    if (!repoPath) { showReviewError(reviewT('openRepoFirst')); return }
    if (!selectedBranch) { showReviewError(reviewT('selectBranchFirst')); return }
    if (!lastFiles.length) { showReviewError(reviewT('noChangesToReview')); return }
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
      started = await startReviewRun({
        cwd: reviewRepoPath,
        base: reviewBaseBranch,
        branch: reviewedBranch,
        agents: reviewAgents,
        // Carries the PR number, title and body alongside the author's
        // note — the engine only sees the diff, so this is the only way
        // any of it reaches the prompt.
        context: reviewOverview,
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
    // In a terminal when the daemon opened one for it, as it says.
    const task = started.task ?? null
    if (task) state.showTerminal?.(task, started.terminals?.[0] ?? null)
    showRun({ id: started.run_id, branch: reviewedBranch, base: reviewBaseBranch, agents: reviewAgents.join(','), in_terminal: task !== null })
  }

  // The review shown, and how to leave it: picking another or closing the
  // panel only stops following it, the daemon carries on with it.
  let shown: { leave: () => void } | null = null

  const showRun = (run: ShownRun): void => {
    shown?.leave()
    const mine = { leave: (): void => {} }
    shown = mine
    void follow(run, () => shown === mine, leave => { mine.leave = leave })
  }

  const dispose = (): void => {
    shown?.leave()
    shown = null
  }

  return { handleAiReviewClick, showRun, dispose }
}
