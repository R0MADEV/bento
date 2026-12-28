import { progressBar } from '../tasks/tasksListView'
import { reviewT } from './i18n'
import type { ReviewGroup } from './reviewGroups'
import { isLive } from './reviewRuns'

// The bars at the foot of the sidebar, as Tasks sums up its tasks: how many
// of every project's reviews are finished, and how many are under way.

export interface ReviewSummary {
  done: { done: number; total: number }
  running: { done: number; total: number }
}

export function reviewSummary(groups: ReviewGroup[]): ReviewSummary {
  let total = 0
  let finished = 0
  let live = 0
  for (const group of groups) {
    for (const run of group.rows) {
      total += 1
      if (run.state === 'done') finished += 1
      if (isLive(run)) live += 1
    }
  }
  return { done: { done: finished, total }, running: { done: live, total } }
}

/** The two bars, Tasks' own; none while there is no review to count. */
export function renderReviewSummary(groups: ReviewGroup[]): HTMLElement[] {
  const summary = reviewSummary(groups)
  if (summary.done.total === 0) return []
  return [progressBar(reviewT('summaryDone'), summary.done), progressBar(reviewT('summaryRunning'), summary.running)]
}
