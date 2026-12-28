import type { WorktreeHub } from '../tasks/tasksPanelContext'

// One agents hub per task for the whole app: the Tasks panel's dock and the
// Review panel's show the same terminals of a task, never two hubs attached
// to them at once (each would restore and save the same slots).

export interface TaskHub extends WorktreeHub {
  /** Brings the terminal `ptyId` into view, adopting it if it is new. */
  show: (ptyId: string) => Promise<void>
}

const hubs = new Map<string, TaskHub>()
const making = new Map<string, Promise<TaskHub>>()

async function createHub(path: string): Promise<TaskHub> {
  const { createAgentsPanel } = await import('./AgentsPanel')
  return createAgentsPanel(path, { storageScope: `bento.agents.wt:${path}`, publishToDock: false, task: path })
}

/** Every task's hub made so far, by the task's folder. */
export function taskHubs(): Map<string, TaskHub> {
  return hubs
}

/** The hub of the task at `path`, made the first time it is asked for. */
export async function hubForTask(path: string, create: (path: string) => TaskHub | Promise<TaskHub> = createHub): Promise<TaskHub> {
  const existing = hubs.get(path)
  if (existing) return existing
  const pending = making.get(path)
  if (pending) return pending
  const made = Promise.resolve(create(path)).then(hub => {
    hubs.set(path, hub)
    making.delete(path)
    return hub
  })
  making.set(path, made)
  return made
}

/** The task is gone (or its hub was ended): the next ask makes a new one. */
export function forgetTaskHub(path: string): void {
  hubs.delete(path)
  making.delete(path)
}
