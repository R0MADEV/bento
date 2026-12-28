import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import { acquireTaskHub, releaseTaskHub, type TaskHub } from '../agents/taskHubs'
import { reviewT } from './i18n'
import { forgetReviewReport } from './reviewRuns'
import { createTerminalReport, type TerminalReport } from './reviewTerminalReport'

// The Review panel's right-hand dock: the terminals of the task a review is
// done in, the same hub the Tasks panel docks, so the agent can be talked to
// (and asked to fix what it found) beside the code it reviewed.

export interface ReviewTerminalDock {
  element: HTMLElement
  resizer: HTMLElement
  /** Opens the dock on `task` and brings the terminal `ptyId` into view. */
  show: (task: string, ptyId: string | null) => Promise<void>
  /** The report of the review done in that terminal, above it; null hides it. */
  showReport: (report: TerminalReport | null) => void
  dispose: () => void
}

/** How the dock holds the tasks' hubs: the app's (taskHubs) unless a test says otherwise. */
export interface TaskHubHold {
  acquire: (task: string) => TaskHub | Promise<TaskHub>
  release: (task: string, hub: TaskHub) => void
}

interface HeldHub {
  hub: Promise<TaskHub>
  /** Once made. */
  made: TaskHub | null
}

const APP_HUBS: TaskHubHold = { acquire: task => acquireTaskHub(task), release: releaseTaskHub }

export function createReviewTerminalDock(container: HTMLElement, hubs: TaskHubHold = APP_HUBS): ReviewTerminalDock {
  let shown: TaskHub | null = null
  let wanted = ''
  // The hubs this dock holds, by task: each held once, let go on dispose.
  const holding = new Map<string, HeldHub>()

  const cs = createCollapsibleSidebar({
    storageKey: 'bento.review.terminal',
    title: reviewT('terminal'),
    defaultWidth: 460,
    minWidth: 260,
    minRemaining: 420,
    container,
    side: 'right',
  })
  cs.list.classList.add('tasks-term-dock')
  const report = createTerminalReport(forgetReviewReport)
  cs.list.replaceChildren(report.element)

  const hold = (task: string): Promise<TaskHub> => {
    const existing = holding.get(task)
    if (existing) return existing.hub
    const entry: HeldHub = { hub: Promise.resolve(hubs.acquire(task)), made: null }
    entry.hub = entry.hub.then(hub => { entry.made = hub; return hub })
    holding.set(task, entry)
    return entry.hub
  }

  const letGo = (task: string, entry: HeldHub): void => {
    if (entry.made) {
      hubs.release(task, entry.made)
      return
    }
    void entry.hub.then(hub => hubs.release(task, hub))
  }

  const show = async (task: string, ptyId: string | null): Promise<void> => {
    wanted = task
    if (cs.element.classList.contains('collapsed')) cs.toggle()
    const hub = await hold(task)
    // Another review was picked while the hub was being made.
    if (wanted !== task) return
    if (shown !== hub) {
      shown?.persist()
      shown?.setActive(false)
      shown = hub
      hub.setActive(true)
      cs.list.replaceChildren(report.element, hub.element)
      requestAnimationFrame(() => hub.fit())
    }
    if (ptyId) await hub.show(ptyId)
  }

  const dispose = (): void => {
    shown?.persist()
    shown?.setActive(false)
    shown = null
    // The hubs are the tasks', not this panel's: let go of them, and the
    // last panel holding one disposes it.
    for (const [task, entry] of holding) letGo(task, entry)
    holding.clear()
  }

  return { element: cs.element, resizer: cs.resizer, show, showReport: report.show, dispose }
}
