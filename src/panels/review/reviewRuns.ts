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

export function isLive(run: ReviewRunInfo): boolean {
  return run.state === 'queued' || run.state === 'running'
}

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

/** What can be done to it from its row. */
export function runActions(run: ReviewRunInfo): ReviewRunAction[] {
  if (isLive(run)) return ['stop']
  if (run.state === 'done') return ['dismiss']
  return ['relaunch', 'dismiss']
}

export interface StartedRun {
  run_id: string
  fresh: boolean
  /** For one in terminals: where it is, or why it could not open. */
  task?: string | null
  terminals?: string[]
  error?: string | null
}

/** The task and the first terminal a review is done in, if it is in one. */
export function terminalOf(run: Pick<ReviewRunInfo, 'task' | 'terminals'>): { task: string; ptyId: string | null } | null {
  if (!run.task) return null
  return { task: run.task, ptyId: run.terminals?.[0] ?? null }
}

export const cancelReviewRun = (id: string): Promise<void> => invoke<void>('review_cancel', { id })
export const relaunchReviewRun = (id: string): Promise<StartedRun> => invoke<StartedRun>('review_relaunch', { id })
export const dismissReviewRun = (id: string): Promise<void> => invoke<void>('review_dismiss', { id })
