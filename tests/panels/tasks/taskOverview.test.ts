import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { applyOverview, emptyTaskState, loadTaskOverview, type TaskOverviewRow } from '../../../src/panels/tasks/taskOverview'

const facts = (extra: Record<string, unknown> = {}) => ({
  changes: 0, ahead: 0, behind: 0, upstreamState: 'synced', upstreamBehind: 0, pr: null,
  rebaseActive: false, rebaseCurrent: null, rebaseTotal: null, backupDiffers: false, ...extra,
})

// What `tasks.overview` answers (`daemon/bento-daemon/src/ipc/task_overview.rs`).
const row = (path: string, extra: Partial<TaskOverviewRow> = {}): TaskOverviewRow => ({
  path, branch: 'task/a', head: 'abc', is_main: false,
  status: { total: 0 },
  upstream: { name: null, state: 'synced', ahead: 0, behind: 0 },
  running: false, facts: facts(), agents: [], rebase: null, backup: null,
  ...extra,
} as TaskOverviewRow)

describe('the tasks overview, from the core', () => {
  beforeEach(() => { invoke.mockReset() })

  it('asks the daemon once for the repo, counted against the chosen base', async () => {
    invoke.mockResolvedValue([row('/r/a')])
    const rows = await loadTaskOverview('/r', 'develop')
    expect(invoke).toHaveBeenCalledWith('task_overview', { repo: '/r', base: 'develop' })
    expect(rows).toHaveLength(1)
  })

  it('fills the panel state from the rows, and says which changed and which run', () => {
    const pr = { number: 7, state: 'OPEN' }
    const backup = { available: true, different: true, hash: 'h', short: 'abc1234', subject: 'before' }
    const rebase = { active: true, current: 1, total: 3 }
    const state = emptyTaskState()
    const { statuses, running } = applyOverview([
      row('/r/a', { status: { total: 4 } as TaskOverviewRow['status'], running: true, facts: facts({ ahead: 2, behind: 1, pr }) as TaskOverviewRow['facts'] }),
      row('/r/b', { backup: backup as TaskOverviewRow['backup'], rebase: rebase as TaskOverviewRow['rebase'], upstream: { name: 'origin/b', state: 'behind', ahead: 0, behind: 5 } }),
    ], state)

    expect(statuses.get('/r/a')).toBe(4)
    expect([...running]).toEqual(['/r/a'])
    expect(state.aheadBehind.get('/r/a')).toEqual({ ahead: 2, behind: 1 })
    expect(state.pr.get('/r/a')).toEqual(pr)
    expect(state.pr.get('/r/b')).toBeNull()
    expect(state.backup.get('/r/b')).toEqual(backup)
    expect(state.rebase.get('/r/b')).toEqual(rebase)
    expect(state.upstream.get('/r/b')).toEqual({ name: 'origin/b', state: 'behind', ahead: 0, behind: 5 })
    expect(state.facts.get('/r/a')?.ahead).toBe(2)
  })

  it('forgets a backup or a rebase that is gone', () => {
    const state = emptyTaskState()
    state.backup.set('/r/a', { available: true, different: true, hash: 'h', short: 's', subject: 'x' })
    state.rebase.set('/r/a', { active: true } as never)
    applyOverview([row('/r/a')], state)
    expect(state.backup.has('/r/a')).toBe(false)
    expect(state.rebase.has('/r/a')).toBe(false)
  })
})
