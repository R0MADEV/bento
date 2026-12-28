import type { UnlistenFn } from '@tauri-apps/api/event'
import { buildReviewRunsList } from './ReviewRunsList'
import { reviewT } from './i18n'
import { filterReviewGroups, listReviewGroups, watchReviewGroups, type ReviewGroup } from './reviewGroups'
import {
  cancelReviewRun,
  dismissReviewRun,
  relaunchReviewRun,
  terminalOf,
  type ReviewRunInfo,
  type ShownRun,
} from './reviewRuns'

// Keeps the sidebar's reviews as the daemon has them — every project's, by
// project, as Tasks lists the tasks — and turns a pick into the review
// shown: its project opened, its report in the drawer, its terminal docked.

const COLLAPSED_KEY = 'bento.review.collapsedProjects'

export interface ReviewRunsControllerState {
  getRepoPath: () => string
  /** Shows a review in the drawer, following it if it still runs. */
  showRun: (run: ShownRun) => void
  /** Shows the terminal a review is done in, in its task's dock. */
  showTerminal?: (task: string, ptyId: string | null) => void
  /** Opens another project in Review: the one of the review picked. */
  openProject?: (project: string) => void
  /** The groups as they came, for what sums them up (the bars at the foot). */
  onGroups?: (groups: ReviewGroup[]) => void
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
    state.onGroups?.(groups)
  }

  const allRuns = (): ReviewRunInfo[] => groups.flatMap(group => group.rows)

  const pick = (run: ReviewRunInfo): void => {
    selectedId = run.id
    paint()
    if (run.cwd !== state.getRepoPath()) state.openProject?.(run.cwd)
    state.showRun(run)
    const place = terminalOf(run)
    if (place) state.showTerminal?.(place.task, place.ptyId)
  }

  const toggleProject = (project: string): void => {
    if (collapsed.has(project)) collapsed.delete(project)
    else collapsed.add(project)
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]))
    paint()
  }

  const refresh = async (): Promise<void> => {
    const listed = await listReviewGroups().catch(() => groups)
    // An older daemon has no such command and answers nothing usable.
    groups = Array.isArray(listed) ? listed : []
    paint()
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
    onOpenTerminal: run => {
      const place = terminalOf(run)
      if (place) state.showTerminal?.(place.task, place.ptyId)
    },
    onToggleProject: toggleProject,
  })
  element.append(filter, list.element)

  void watchReviewGroups(listed => { groups = Array.isArray(listed) ? listed : []; paint() }).then(stop => {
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
