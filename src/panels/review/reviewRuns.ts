import { invoke } from '@tauri-apps/api/core'
import { reviewT } from './i18n'

// The reviews the daemon runs (`review_runs` there): it decides their state,
// which one is the same as another, how many run at once. This only names
// them for the panel and carries the requests.

export type ReviewRunState = 'queued' | 'running' | 'done' | 'failed' | 'cancelled' | 'interrupted'

export interface ReviewRunInfo {
  id: string
  cwd: string
  base: string
  /** The branch reviewed; null for the uncommitted changes. */
  branch: string | null
  /** The agents, comma-separated, as they were asked for. */
  agents: string
  state: ReviewRunState
  stage: { index: number; total: number; agent: string } | null
  /** In the final verification pass. */
  synthesis: boolean
  error: string | null
  started_at: number
  ended_at: number | null
  /** Done by agents in terminals of a task, where it goes on as a conversation. */
  in_terminal?: boolean
  /** That task's folder and its agents' terminals, once open. */
  task?: string | null
  terminals?: string[]
}

/** What a review shown needs to be followed and painted. */
export type ShownRun = Pick<ReviewRunInfo, 'id' | 'branch' | 'base' | 'agents'> & Partial<Pick<ReviewRunInfo, 'in_terminal'>>

export type ReviewRunAction = 'stop' | 'relaunch' | 'dismiss'

export function runTitle(run: Pick<ReviewRunInfo, 'branch'>): string {
  return run.branch ?? reviewT('runWorkingTree')
}

const ENDED: Record<Exclude<ReviewRunState, 'queued' | 'running'>, Parameters<typeof reviewT>[0]> = {
  done: 'runDone',
  failed: 'runFailed',
  cancelled: 'runCancelled',
  interrupted: 'runInterrupted',
}

/** Where it is: waiting, which stage with whom, verifying, or how it ended. */
export function runProgress(run: ReviewRunInfo): string {
  if (run.state === 'queued') return reviewT('runQueued')
  if (run.state !== 'running') return reviewT(ENDED[run.state])
  if (run.synthesis) return reviewT('runSynthesis')
  if (!run.stage) return reviewT('runStarting')
  return `${run.stage.index}/${run.stage.total} · ${run.stage.agent}`
}

export interface StartedRun {
  run_id: string
  fresh: boolean
  /** For one in terminals: where it is, or why it could not open. */
  task?: string | null
  terminals?: string[]
  error?: string | null
}

export interface ReviewRunRequest {
  cwd: string
  base: string
  /** Null for the uncommitted changes. */
  branch: string | null
  agents: string[]
  /** The PR and the author's note, the only way they reach the prompt. */
  context: string
}

/** Launches a review in terminals of the branch's task, where the agent stays to be talked to. */
export const startReviewRun = (request: ReviewRunRequest): Promise<StartedRun> =>
  invoke<StartedRun>('review_start', { ...request, inTerminal: true })

// The reports deleted from this window, so their review says so instead of
// "left no report". Only this window's: the daemon keeps no such mark.
const deletedReports = new Set<string>()

/** Deletes review `id`'s report everywhere (the daemon refuses it for a live one). */
export async function forgetReviewReport(id: string): Promise<void> {
  await invoke<void>('review_forget_report', { id })
  deletedReports.add(id)
}

export function reportWasDeleted(id: string): boolean {
  return deletedReports.has(id)
}

export const cancelReviewRun = (id: string): Promise<void> => invoke<void>('review_cancel', { id })
export const relaunchReviewRun = (id: string): Promise<StartedRun> => invoke<StartedRun>('review_relaunch', { id })
export const dismissReviewRun = (id: string): Promise<void> => invoke<void>('review_dismiss', { id })
