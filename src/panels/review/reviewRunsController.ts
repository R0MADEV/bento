import type { UnlistenFn } from '@tauri-apps/api/event'
import { buildReviewRunsList } from './ReviewRunsList'
import { reviewT } from './i18n'
import {
  filterReviewGroups,
  readReviewOverview,
  watchReviewOverview,
  type ReviewGroup,
  type ReviewGroupRow,
  type ReviewOverview,
  type ReviewSummary,
} from './reviewGroups'
import { cancelReviewRun, dismissReviewRun, relaunchReviewRun, type ShownRun } from './reviewRuns'

// Keeps the sidebar's reviews as the daemon has them — every project's, by
// project, as Tasks lists the tasks — and turns a pick into the review
// shown: its project opened, then its terminal docked or its report in the
// drawer, as the daemon says the row opens.

const COLLAPSED_KEY = 'bento.review.collapsedProjects'

export interface ReviewRunsControllerState {
  getRepoPath: () => string
  /** Shows a review's report (above its terminal or in the drawer), following it if it still runs. */
  showRun: (run: ShownRun) => void
  /** Shows the terminal a review is done in, in its task's dock. */
  showTerminal?: (task: string, ptyId: string | null) => void
  /** Opens another project in Review: the one of the review picked. */
  openProject?: (project: string) => void
  /** The daemon's summary of them, for the bars at the foot. */
  onSummary?: (summary: ReviewSummary | null) => void
}

export interface ReviewRunsController {
  element: HTMLElement
  /** Marks `id` as the one shown, once the list has it: one just launched. */
  select: (id: string) => Promise<void>
  /** Reads the list again. */
  refresh: () => Promise<void>
  dispose: () => void
}

function savedCollapsed(): Set<string> {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? '[]')
    return new Set(Array.isArray(saved) ? saved.filter((item): item is string => typeof item === 'string') : [])
  } catch {
    return new Set()
  }
}

export function buildReviewRunsController(state: ReviewRunsControllerState): ReviewRunsController {
  let groups: ReviewGroup[] = []
  let summary: ReviewSummary | null = null
  let selectedId: string | null = null
  let filterText = ''
  const collapsed = savedCollapsed()
  let unlisten: UnlistenFn | null = null
  let disposed = false

  const element = Object.assign(document.createElement('div'), { className: 'review-runs-panel' })
  const filter = Object.assign(document.createElement('input'), { className: 'tasks-filter-input', type: 'text', placeholder: reviewT('filterRuns') })
  filter.addEventListener('input', () => { filterText = filter.value; paint() })

  const paint = (): void => {
    list.render(filterReviewGroups(groups, filterText), { selectedId, collapsed })
    state.onSummary?.(summary)
  }

  const take = (overview: ReviewOverview): void => {
    groups = overview.groups
    summary = overview.summary
    paint()
  }

  const allRuns = (): ReviewGroupRow[] => groups.flatMap(group => group.rows)

  const openTerminal = (run: ReviewGroupRow): void => {
    if (!run.task) return
    state.showTerminal?.(run.task, run.focus_terminal)
  }

  const pick = (run: ReviewGroupRow): void => {
    selectedId = run.id
    paint()
    if (run.cwd !== state.getRepoPath()) state.openProject?.(run.cwd)
    // Its report follows where the daemon says it opens: above its
    // terminal, or in the drawer once that terminal is gone.
    const inTerminal = run.opens === 'terminal'
    if (inTerminal) openTerminal(run)
    state.showRun({ ...run, in_terminal: inTerminal })
  }

  const toggleProject = (project: string): void => {
    if (collapsed.has(project)) collapsed.delete(project)
    else collapsed.add(project)
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]))
    paint()
  }

  const refresh = async (): Promise<void> => {
    const overview = await readReviewOverview().catch(() => ({ groups, summary }))
    take(overview)
  }

  const relaunch = async (id: string): Promise<void> => {
    const started = await relaunchReviewRun(id).catch(() => null)
    if (!started) return
    await refresh()
    const again = allRuns().find(run => run.id === started.run_id)
    if (again) pick(again)
  }

  const list = buildReviewRunsList({
    onSelect: pick,
    onStop: id => { void cancelReviewRun(id).catch(() => {}) },
    onRelaunch: id => { void relaunch(id) },
    onDismiss: id => { void dismissReviewRun(id).catch(() => {}) },
    onOpenTerminal: openTerminal,
    onToggleProject: toggleProject,
  })
  element.append(filter, list.element)

  void watchReviewOverview(take).then(stop => {
    if (disposed) { stop(); return }
    unlisten = stop
  })
  void refresh()

  return {
    element,
    select: async id => {
      selectedId = id
      await refresh()
    },
    refresh,
    dispose: () => {
      disposed = true
      unlisten?.()
      unlisten = null
    },
  }
}
