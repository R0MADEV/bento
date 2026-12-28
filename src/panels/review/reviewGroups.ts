import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { reviewT } from './i18n'
import type { ReviewRunInfo } from './reviewRuns'

// The reviews as Tasks lists the tasks: by project, as the daemon groups
// them (`review_runs::groups` there). This names what a row shows and
// narrows the list to a filter; the grouping itself is the daemon's.

export type ReviewActivity = 'working' | 'waiting' | 'idle'

export interface ReviewGroupRow extends ReviewRunInfo {
  /** What its agent's terminal is doing, while one is open. */
  activity: ReviewActivity | null
}

export interface ReviewGroup {
  project: string
  name: string
  rows: ReviewGroupRow[]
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

/** The folder of the task it is done in, its last two parts. */
export function runFolder(row: Pick<ReviewGroupRow, 'task'>): string {
  if (!row.task) return ''
  return row.task.replace(/\/$/, '').split('/').slice(-2).join('/')
}

function matches(row: ReviewGroupRow, group: ReviewGroup, needle: string): boolean {
  const haystack = [row.branch ?? '', row.agents, group.name, row.task ?? '']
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

export const listReviewGroups = (): Promise<ReviewGroup[]> => invoke<ReviewGroup[]>('review_groups')

/** Calls `onChange` with the groups each time the reviews move, until unlistened. */
export async function watchReviewGroups(onChange: (groups: ReviewGroup[]) => void): Promise<UnlistenFn> {
  const unlisten = await listen<ReviewGroup[]>('review://groups', event => onChange(event.payload))
  await invoke('review_runs_watch').catch(() => {})
  return unlisten
}
