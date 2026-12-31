import type { WorktreeHub } from '../tasks/tasksPanelContext'

// One agents hub per task for the whole app: the Tasks panel's dock and the
// Review panel's show the same terminals of a task, never two hubs attached
// to them at once (each would restore and save the same slots). Each panel
// holds the hubs it shows and lets them go when it closes: the last one to
// let a hub go disposes it.

export interface TaskHub extends WorktreeHub {
  /** Brings the terminal `ptyId` into view, adopting it if it is new. */
  show: (ptyId: string) => Promise<void>
}

interface Held {
  hub: Promise<TaskHub>
  /** How many panels hold it. */
  holders: number
  /** Once made. */
  made: TaskHub | null
}

const held = new Map<string, Held>()

async function createHub(path: string): Promise<TaskHub> {
  const { createAgentsPanel } = await import('./AgentsPanel')
  return createAgentsPanel(path, { storageScope: taskAgentsScope(path), publishToDock: false, task: path })
}

/** The hub of the task at `path`, made the first time it is asked for; held until released. */
// Where a task's agents keep their history, as the core names it
// (`bento_core::task_agents_scope`).
export function taskAgentsScope(path: string): string {
  return `${TASK_AGENTS_PREFIX}${path}`
}

const TASK_AGENTS_PREFIX = 'bento.agents.wt:'

export function acquireTaskHub(path: string, create: (path: string) => TaskHub | Promise<TaskHub> = createHub): Promise<TaskHub> {
  const existing = held.get(path)
  if (existing) {
    existing.holders += 1
    return existing.hub
  }
  const entry: Held = { hub: Promise.resolve(create(path)), holders: 1, made: null }
  entry.hub = entry.hub.then(hub => {
    entry.made = hub
    return hub
  })
  held.set(path, entry)
  return entry.hub
}

/** A panel lets `hub` go; the last one to do so disposes it. A hub already ended is left alone. */
export function releaseTaskHub(path: string, hub: TaskHub): void {
  const entry = held.get(path)
  if (!entry || entry.made !== hub) return
  entry.holders -= 1
  if (entry.holders > 0) return
  held.delete(path)
  hub.dispose()
}

/** The task is gone: its agents end for every panel, and the next ask makes a new hub. */
export function endTaskHub(path: string): void {
  const entry = held.get(path)
  if (!entry) return
  held.delete(path)
  if (entry.made) {
    entry.made.kill()
    return
  }
  // Still being made: ended as soon as it is.
  void entry.hub.then(hub => hub.kill())
}
