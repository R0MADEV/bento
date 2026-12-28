import { invoke } from '@tauri-apps/api/core'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import { hubForTask, type TaskHub } from '../agents/taskHubs'
import { reviewT } from './i18n'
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

export function createReviewTerminalDock(container: HTMLElement, hubOf: (task: string) => TaskHub | Promise<TaskHub> = hubForTask): ReviewTerminalDock {
  let shown: TaskHub | null = null
  let wanted = ''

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
  const report = createTerminalReport(id => invoke<void>('review_forget_report', { id }))
  cs.list.replaceChildren(report.element)

  const show = async (task: string, ptyId: string | null): Promise<void> => {
    wanted = task
    if (cs.element.classList.contains('collapsed')) cs.toggle()
    const hub = await hubOf(task)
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

  return {
    element: cs.element,
    resizer: cs.resizer,
    show,
    showReport: report.show,
    // The hub is the task's, not this panel's: only stop it polling here.
    dispose: () => { shown?.persist(); shown?.setActive(false); shown = null },
  }
}
