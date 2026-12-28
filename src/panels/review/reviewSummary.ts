import { progressBar } from '../tasks/tasksListView'
import { reviewT } from './i18n'
import type { ReviewSummary } from './reviewGroups'

// The bars at the foot of the sidebar, as Tasks sums up its tasks: how many
// of every project's reviews are finished, and how many are under way. The
// counting is the daemon's (`review.overview`); this only paints it.

/** The two bars, Tasks' own; none while there is no review to count. */
export function renderReviewSummary(summary: ReviewSummary | null): HTMLElement[] {
  if (!summary || summary.total === 0) return []
  return [
    progressBar(reviewT('summaryDone'), { done: summary.done, total: summary.total }),
    progressBar(reviewT('summaryRunning'), { done: summary.live, total: summary.total }),
  ]
}
