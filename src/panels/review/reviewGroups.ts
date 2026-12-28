import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { reviewT } from './i18n'
import type { ReviewRunAction, ReviewRunInfo } from './reviewRuns'

// The reviews as Tasks lists the tasks: by project, as the daemon groups
// them (`review_runs::groups` there). This names what a row shows and
// narrows the list to a filter; the grouping, what each row offers and
// opens, and the summary are the daemon's.

export type ReviewActivity = 'working' | 'waiting' | 'idle'

export interface ReviewGroupRow extends ReviewRunInfo {
  /** What its agent's terminal is doing, while one is open. */
  activity: ReviewActivity | null
  /** Queued or running. */
  live: boolean
  /** Exactly what the row may offer, in order. */
  actions: ReviewRunAction[]
  /** What picking the row shows. */
  opens: 'terminal' | 'report'
  /** The terminal to show when it opens in one. */
  focus_terminal: string | null
  /** The name of the task folder it is done in, as Tasks shows it. */
  folder: string | null
  agent_list: string[]
}

export interface ReviewGroup {
  project: string
  name: string
  rows: ReviewGroupRow[]
}

/** How many reviews of every project are finished, and under way. */
export interface ReviewSummary {
  done: number
  total: number
  live: number
}

export interface ReviewOverview {
  groups: ReviewGroup[]
  /** Null from a daemon that sends none. */
  summary: ReviewSummary | null
}

const ACTIVITY: Partial<Record<ReviewActivity, Parameters<typeof reviewT>[0]>> = {
  working: 'runWorking',
  waiting: 'runWaiting',
}

/** Whether its agent is at it or waiting for the person; nothing when idle. */
export function runActivity(row: Pick<ReviewGroupRow, 'activity'>): string | null {
  const key = row.activity ? ACTIVITY[row.activity] : undefined
  if (!key) return null
  return reviewT(key)
}

function matches(row: ReviewGroupRow, group: ReviewGroup, needle: string): boolean {
  const haystack = [row.branch ?? '', row.agents, group.name, row.folder ?? '']
  return haystack.some(text => text.toLowerCase().includes(needle))
}

/** The groups with only the reviews that match `text`; all of them without one. */
export function filterReviewGroups(groups: ReviewGroup[], text: string): ReviewGroup[] {
  const needle = text.trim().toLowerCase()
  if (!needle) return groups
  const kept: ReviewGroup[] = []
  for (const group of groups) {
    const rows = group.rows.filter(row => matches(row, group, needle))
    if (rows.length) kept.push({ ...group, rows })
  }
  return kept
}

/** What the daemon answered, as an overview; an empty one when it is not one (an older daemon). */
export function asOverview(value: unknown): ReviewOverview {
  const answer = (value ?? {}) as Partial<ReviewOverview>
  const groups = Array.isArray(answer.groups) ? answer.groups : []
  return { groups, summary: answer.summary ?? null }
}

export const readReviewOverview = async (): Promise<ReviewOverview> => asOverview(await invoke<unknown>('review_overview'))

/** Calls `onChange` with the overview each time the reviews move, until unlistened. */
export async function watchReviewOverview(onChange: (overview: ReviewOverview) => void): Promise<UnlistenFn> {
  const unlisten = await listen<unknown>('review://overview', event => onChange(asOverview(event.payload)))
  await invoke('review_runs_watch').catch(() => {})
  return unlisten
}
