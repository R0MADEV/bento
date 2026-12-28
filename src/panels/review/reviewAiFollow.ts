import { invoke } from '@tauri-apps/api/core'
import { icon } from '../../ui/helpers/icons'
import { reviewT } from './i18n'
import { agentLabel, type AgentType } from '../../core/ai/config'
import type { MultiAgentReviewRun } from '../../core/ai/techReview'
import { buildReviewDocument, resolveReviewFollowUpSession, type FollowUpSession } from './reviewDocument'
import { followReviewOnEngine } from './reviewEngineRun'
import { reportWasDeleted, type ShownRun } from './reviewRuns'
import type { TerminalReport } from './reviewTerminalReport'
import { projectName } from './reviewProject'
import { askAboutReview } from '../../ui/askAi'
import { techReviewConversationKey } from '../../core/ai/chatHistory'
import { renderMarkdown } from '../../core/notes/renderMarkdown'
import { createTailPainter } from '../../ui/helpers/tailPainter'

// Following a review the daemon runs, until its report: the progress box
// while it runs, then the report (in the drawer, or above its terminal for
// one done in a terminal), or what could be saved of it when it failed.

export interface ReviewFollowDom {
  reviewDrawerMeta: HTMLElement
  reviewDrawerBody: HTMLElement
}

export interface ReviewFollowState {
  getRepoPath: () => string
  selectedReviewAgents: () => AgentType[]
  showReviewDrawer: () => void
  showTerminalReport?: (report: TerminalReport | null) => void
  mkIconBtn: (cls: string, title: string, ic: string) => HTMLButtonElement
}

/** Follows `run` while `isShown()`; `onLeave` gets how to stop following it. */
export type FollowReview = (run: ShownRun, isShown: () => boolean, onLeave: (leave: () => void) => void) => Promise<void>

interface ProgressBox {
  element: HTMLElement
  status: HTMLElement
  meta: HTMLElement
  stream: HTMLElement
  stopBtn: HTMLButtonElement
  append: (text: string) => void
}

function buildProgressBox(mkIconBtn: ReviewFollowState['mkIconBtn']): ProgressBox {
  const element = Object.assign(document.createElement('div'), { className: 'review-ai-progress' })
  const header = Object.assign(document.createElement('div'), { className: 'review-ai-progress-header' })
  const status = Object.assign(document.createElement('span'), { className: 'review-ai-progress-status', textContent: reviewT('preparingReview') })
  const meta = Object.assign(document.createElement('span'), { className: 'review-ai-progress-meta' })
  const stopBtn = Object.assign(document.createElement('button'), { className: 'review-ai-stop-btn', textContent: reviewT('stop'), disabled: true })
  const stream = Object.assign(document.createElement('pre'), { className: 'review-ai-progress-stream' })
  const toggleBtn = mkIconBtn('review-ai-toggle-btn', reviewT('toggleAgentOutput'), 'chevron-up')
  toggleBtn.addEventListener('click', () => {
    const collapsed = stream.classList.toggle('collapsed')
    toggleBtn.innerHTML = icon(collapsed ? 'chevron-down' : 'chevron-up')
  })
  header.append(status, meta, toggleBtn, stopBtn)
  element.append(header, stream)
  return { element, status, meta, stream, stopBtn, append: createTailPainter(stream, 40_000) }
}

/** Says how long it has run and how much the agents wrote; gives how to stop saying it. */
function startElapsedTimer(box: ProgressBox): () => void {
  const startedAt = Date.now()
  const timer = setInterval(() => {
    const seconds = Math.floor((Date.now() - startedAt) / 1000)
    const chars = box.stream.textContent?.length ?? 0
    box.meta.textContent = chars ? reviewT('progressMeta', { chars, seconds }) : `${seconds}s`
  }, 500)
  return () => clearInterval(timer)
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

/** Why a review shows no report: its agents' failures, a report deleted, or none left. */
function noReportReason(agentRuns: MultiAgentReviewRun[], runId: string): string {
  // The daemon names why each agent failed — not installed, timed out,
  // answered nothing: the one thing the reader could not already see.
  const errors: string[] = []
  for (const agentRun of agentRuns) {
    if (!agentRun.error) continue
    errors.push(agentRun.error)
  }
  if (errors.length) return errors.join(' · ')
  if (reportWasDeleted(runId)) return reviewT('runReportDeleted')
  return reviewT('runNoReport')
}

const withReport = (agentRuns: MultiAgentReviewRun[]): MultiAgentReviewRun[] => agentRuns.filter(agentRun => agentRun.report)

export function createReviewFollower(dom: ReviewFollowDom, state: ReviewFollowState): FollowReview {
  const { reviewDrawerMeta, reviewDrawerBody } = dom

  const showFollowError = (message: string, inTerminal: boolean): void => {
    console.error('[AI Review]', message)
    if (inTerminal) {
      state.showTerminalReport?.({ status: message })
      return
    }
    reviewDrawerBody.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-error', textContent: message }))
    state.showReviewDrawer()
  }

  return async (run, isShown, onLeave) => {
    const repoPath = state.getRepoPath()
    const base = run.base
    const branch = run.branch ?? run.base
    const named = run.agents.split(',').filter(Boolean) as AgentType[]
    const agents = named.length ? named : state.selectedReviewAgents()
    const agent = agents.at(-1) ?? agents[0]
    // One done in a terminal reports above that terminal: the center keeps
    // the files under review, and the conversation is in the terminal.
    const inTerminal = run.in_terminal === true

    const box = buildProgressBox(state.mkIconBtn)
    if (inTerminal) {
      state.showTerminalReport?.({ status: reviewT('reviewingInTerminal'), meta: branch })
    } else {
      state.showTerminalReport?.(null)
      reviewDrawerMeta.textContent = ''
      reviewDrawerBody.replaceChildren(box.element)
      state.showReviewDrawer()
    }
    const stopTimer = startElapsedTimer(box)

    let stopped = false
    // Set while it is followed so Stop can reach the agents in the daemon.
    let cancelEngineRun: (() => void) | null = null
    box.stopBtn.addEventListener('click', () => {
      if (stopped || !cancelEngineRun) return
      stopped = true
      box.stopBtn.disabled = true
      box.status.textContent = reviewT('stoppingReview')
      // Reaches the agents in the daemon, not just this listener: they are
      // minutes long and billable.
      cancelEngineRun()
    })

    // What came in so far, kept so a failure halfway still shows it.
    let commit = ''
    let runId: string | undefined = run.id
    let finishedRuns: MultiAgentReviewRun[] = []
    let lastBatchRuns: MultiAgentReviewRun[] = []
    // The document the engine built and the daemon filed: the one every
    // client reopens. Built here only when the engine sent none.
    let engineDocument: string | null = null

    const documentOf = async (agentRuns: MultiAgentReviewRun[]): Promise<string> => {
      if (engineDocument !== null) return engineDocument
      const meta = { branch, base, commit, compareAgents: agents.length > 1, fallbackAgentLabel: agentLabel(agent) }
      return buildReviewDocument(meta, agentRuns)
    }

    const showResult = (content: string, followUpSession: FollowUpSession): void => {
      const meta = `${branch} · ${commit.slice(0, 7)}`
      if (inTerminal) {
        state.showTerminalReport?.({ content, meta, runId: run.id })
        return
      }
      reviewDrawerMeta.textContent = meta
      reviewDrawerBody.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-drawer-result', innerHTML: renderMarkdown(content) }))
      state.showReviewDrawer()
      // The session's agent comes as text from Rust; it only counts if it is
      // one the UI knows how to paint.
      const sessionAgent = followUpSession.sessionAgent as AgentType | null
      askAboutReview({
        content,
        repoPath,
        agent: sessionAgent ?? agent,
        key: techReviewConversationKey(repoPath, branch),
        title: `${projectName(repoPath)} · ${branch}`,
        branch,
        runId,
      }, { open: false })
    }

    const showDocument = async (agentRuns: MultiAgentReviewRun[]): Promise<void> => {
      const [content, followUpSession] = await Promise.all([
        documentOf(agentRuns),
        resolveReviewFollowUpSession(agentRuns, agentRuns.length),
      ])
      showResult(content, followUpSession)
    }

    const renderOutcome = async (agentRuns: MultiAgentReviewRun[]): Promise<void> => {
      if (stopped) throw new Error(reviewT('reviewStopped'))
      // A finished review replays its document alone: that is the report.
      const nothingWritten = !withReport(agentRuns).length && engineDocument === null
      if (nothingWritten) throw new Error(noReportReason(agentRuns, run.id))
      await showDocument(agentRuns)
    }

    // Never discards findings on a failure or a stop: shows what there is,
    // with the error as a note, instead of wiping the drawer.
    const salvage = async (error: unknown): Promise<void> => {
      const salvaged = withReport(finishedRuns.length ? finishedRuns : lastBatchRuns)
      const nothingToSalvage = !salvaged.length && engineDocument === null
      if (nothingToSalvage) {
        showFollowError(messageOf(error), inTerminal)
        return
      }
      await showDocument(salvaged)
      if (inTerminal) return
      const note = Object.assign(document.createElement('div'), { className: 'review-error', textContent: reviewT('incompleteReview', { error: messageOf(error) }) })
      reviewDrawerBody.prepend(note)
      note.scrollIntoView({ block: 'start', behavior: 'smooth' })
    }

    try {
      // Only the sha, for the drawer's heading and a document built here.
      commit = await invoke<string>('git_rev_parse', { path: repoPath, reference: branch }).catch(() => '')
      // Another was picked while this one asked: following it now would
      // leave a stream nobody can leave.
      if (!isShown()) return
      // One done in terminals is there, with the person: the drawer only
      // waits for its report, and says so.
      box.status.textContent = inTerminal ? reviewT('reviewingInTerminal') : reviewT('reviewingWithAgents', { count: agents.length })
      const engineRun = followReviewOnEngine(
        { runId: run.id, agents },
        {
          // Kept per stage, so a failure halfway still shows what was in.
          onRun: (_agentRun, agentRuns) => { lastBatchRuns = agentRuns },
          onRunId: id => { runId = id },
          onDocument: written => { engineDocument = written },
          onStatus: text => { box.status.textContent = text },
          // What the agent is looking at, as the progress line.
          onTool: tool => { box.status.textContent = tool.slice(0, 1_000) },
          onChunk: box.append,
        },
      )
      onLeave(engineRun.leave)
      // Stop now reaches the agents themselves, not just this listener.
      cancelEngineRun = engineRun.cancel
      box.stopBtn.disabled = false
      finishedRuns = await engineRun.done.finally(() => {
        cancelEngineRun = null
        box.stopBtn.disabled = true
      })
      // Another review was picked meanwhile: the drawer is that one's.
      if (!isShown()) return
      await renderOutcome(finishedRuns)
    } catch (error) {
      if (!isShown()) return
      await salvage(error)
    } finally {
      stopTimer()
      if (isShown() && !stopped) reviewDrawerMeta.textContent = reviewDrawerMeta.textContent || reviewT('title')
    }
  }
}
