import type { Worktree } from '../../core/git/worktree'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import { taskT } from './i18n'
import type { TasksPanelCtx, WorktreeHub } from './tasksPanelContext'

// Right-hand dock with the selected worktree's agents hub, so the terminal
// stays in view next to the changes instead of replacing them. Hubs are only
// created while the dock is open, so browsing tasks with it folded spawns no
// shells; once created they live in ctx.worktreeTerminals and keep their
// terminals when another worktree is shown, but stop polling until shown again.
export function createTerminalDock(ctx: TasksPanelCtx, panelId: string, container: HTMLElement): { element: HTMLElement; resizer: HTMLElement } {
  let current: Worktree | null = null

  const cs = createCollapsibleSidebar({
    storageKey: `bento.tasks.${panelId}.terminal`,
    title: taskT('terminal'),
    defaultWidth: 460,
    minWidth: 260,
    minRemaining: 320,
    container,
    side: 'right',
    onToggle: collapsed => { if (!collapsed) void mount() },
  })
  cs.list.classList.add('tasks-term-dock')
  const isCollapsed = (): boolean => cs.element.classList.contains('collapsed')

  const hubFor = async (wt: Worktree): Promise<WorktreeHub> => {
    const existing = ctx.worktreeTerminals.get(wt.path)
    if (existing) return existing
    const { createAgentsPanel } = await import('../agents/AgentsPanel')
    // A concurrent mount may have created it while the module loaded.
    const raced = ctx.worktreeTerminals.get(wt.path)
    if (raced) return raced
    const hub = createAgentsPanel(wt.path, { storageScope: `bento.agents.wt:${wt.path}`, publishToDock: false, task: wt.path })
    ctx.worktreeTerminals.set(wt.path, hub)
    return hub
  }

  const mount = async (): Promise<void> => {
    const wt = current
    if (!wt || isCollapsed()) return
    const hub = await hubFor(wt)
    const selectionMovedOn = current !== wt || isCollapsed()
    if (selectionMovedOn) return
    if (cs.list.firstElementChild === hub.element) return
    // Detaching only hides the outgoing hub; persist it in case the app
    // closes without a clean dispose.
    const outgoing = [...ctx.worktreeTerminals.values()].find(h => h.element === cs.list.firstElementChild)
    outgoing?.persist()
    // Only the hub on screen keeps polling the daemon.
    outgoing?.setActive(false)
    hub.setActive(true)
    cs.list.replaceChildren(hub.element)
    requestAnimationFrame(() => hub.fit())
  }

  ctx.showTerminal = wt => { current = wt; void mount() }
  ctx.revealTerminal = wt => {
    current = wt
    if (isCollapsed()) cs.toggle() // onToggle mounts it
    else void mount()
  }
  // The worktree is gone: end its agents too, not just their view.
  ctx.forgetTerminal = path => {
    ctx.worktreeTerminals.get(path)?.kill()
    ctx.worktreeTerminals.delete(path)
    if (current?.path !== path) return
    current = null
    cs.list.replaceChildren()
  }

  return { element: cs.element, resizer: cs.resizer }
}
