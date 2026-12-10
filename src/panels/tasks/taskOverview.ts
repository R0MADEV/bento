import { invoke } from '@tauri-apps/api/core'
import type { TaskFacts } from '../../generated/bindings/TaskFacts'
import type { BackupStatus, PrStatus, RebaseStatus, UpstreamStatus } from '../../core/git/gitTypes'
import type { TaskAgent } from './taskAgents'

// A project's tasks with everything their rows show, in one answer from the
// daemon (`tasks.overview`), the same the CLI and the phone draw: the counts
// against the base, the pull request it already asked GitHub for, whether
// its stack runs, a rebase stopped halfway and a backup left behind.

export type TaskUpstream = Pick<UpstreamStatus, 'state' | 'ahead' | 'behind'> & { name: string | null }

export interface TaskOverviewRow {
  path: string
  branch: string | null
  head: string
  is_main: boolean
  status: { total: number }
  upstream: TaskUpstream
  running: boolean
  facts: TaskFacts
  agents: TaskAgent[]
  rebase: RebaseStatus | null
  backup: BackupStatus | null
}

export function loadTaskOverview(repo: string, base: string | null): Promise<TaskOverviewRow[]> {
  return invoke<TaskOverviewRow[]>('task_overview', { repo, base })
}

/// What the panel keeps per task path, filled from the overview.
export interface TaskState {
  aheadBehind: Map<string, { ahead: number; behind: number }>
  pr: Map<string, PrStatus | null>
  backup: Map<string, BackupStatus>
  rebase: Map<string, RebaseStatus>
  upstream: Map<string, TaskUpstream>
  facts: Map<string, TaskFacts>
}

export function emptyTaskState(): TaskState {
  return { aheadBehind: new Map(), pr: new Map(), backup: new Map(), rebase: new Map(), upstream: new Map(), facts: new Map() }
}

/// Puts `rows` into `state`; answers each task's changes and which run.
export function applyOverview(rows: TaskOverviewRow[], state: TaskState): { statuses: Map<string, number>; running: Set<string> } {
  const statuses = new Map<string, number>()
  const running = new Set<string>()
  for (const row of rows) {
    const { path, facts } = row
    statuses.set(path, row.status.total)
    if (row.running) running.add(path)
    state.facts.set(path, facts)
    state.aheadBehind.set(path, { ahead: facts.ahead, behind: facts.behind })
    state.pr.set(path, facts.pr ?? null)
    state.upstream.set(path, row.upstream)
    setOrForget(state.backup, path, row.backup)
    setOrForget(state.rebase, path, row.rebase)
  }
  return { statuses, running }
}

function setOrForget<T>(map: Map<string, T>, key: string, value: T | null): void {
  if (value === null) { map.delete(key); return }
  map.set(key, value)
}
