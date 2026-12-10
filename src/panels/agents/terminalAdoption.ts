import { invoke } from '@tauri-apps/api/core'

// Desktop agent terminals always get this prefix (see addAgent). Before
// terminals carried a scope, it was the only sign that one belonged to some
// desktop panel; it still keeps those older ones out of the main hub.
const DESKTOP_AGENT_PREFIX = 'pty-agent-'

// A daemon terminal as `pty_list` reports it: `scope` says what it was opened
// for (`task:<worktree>` for a task's docked terminal), null for a general one.
export interface DaemonTerminal {
  id: string
  scope?: string | null
}

// The panel deciding. A worktree hub has its task's scope (null until known);
// the main hub has none and adopts general terminals.
export interface AdoptingPanel {
  adoptsGeneral: boolean
  scope: string | null
}

// Whether a panel should take over a daemon terminal it doesn't track. A task's
// terminal belongs to that task's hub, wherever it was opened (here, the CLI);
// the main hub takes only general ones opened outside the desktop (phone, CLI).
export function shouldAdoptTerminal(terminal: DaemonTerminal, knownIds: Set<string>, panel: AdoptingPanel): boolean {
  if (knownIds.has(terminal.id)) return false
  if (panel.scope) return terminal.scope === panel.scope
  if (!panel.adoptsGeneral) return false
  if (terminal.scope) return false
  return !terminal.id.startsWith(DESKTOP_AGENT_PREFIX)
}

// The slots whose terminal the daemon no longer has and that can go, last
// first so they can be removed in that order: a phone's shell (no session to
// resume) or one already marked exited. A desktop agent that just lost its
// terminal stays, to be resumed.
export function slotsToDrop(slots: Array<{ ptyId: string; exited?: boolean }>, listed: DaemonTerminal[]): number[] {
  const daemonIds = new Set<string>()
  for (const terminal of listed) daemonIds.add(terminal.id)
  const dropped: number[] = []
  for (let index = slots.length - 1; index >= 0; index--) {
    const slot = slots[index]
    const isGone = !daemonIds.has(slot.ptyId)
    const canGo = slot.ptyId.startsWith('pty-mobile-') || Boolean(slot.exited)
    if (isGone && canGo) dropped.push(index)
  }
  return dropped
}

// A task hub's scope as the daemon spells it (`bento_core::task_scope`), asked
// once. The getter answers null until it arrives, and always without a task.
export function scopeOfTask(task?: string): () => string | null {
  let scope: string | null = null
  if (task) void invoke<string>('task_scope', { path: task }).then(answer => { scope = answer }).catch(() => {})
  return () => scope
}
