// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { refreshTaskRow } from '../../../src/panels/tasks/taskRowRefresh'
import { emptyTaskState, type TaskOverviewRow } from '../../../src/panels/tasks/taskOverview'

function row(path: string, total: number, ahead: number): TaskOverviewRow {
  return {
    path, branch: path, head: 'h', is_main: false,
    status: { total },
    upstream: { state: 'ahead', ahead, behind: 0, name: `origin/${path}` },
    running: false,
    facts: { changes: total, ahead, behind: 0, upstreamState: 'ahead', upstreamBehind: 0, pr: null } as unknown as TaskOverviewRow['facts'],
    agents: [], rebase: null, backup: null,
  }
}

// A push, a sync or a new PR blanked the task list and read every task again;
// only the task it was done on changes, so only its row is read and redrawn.
describe('refreshing one task after an action', () => {
  it('updates only that task and redraws without blanking the list', async () => {
    const state = emptyTaskState()
    state.aheadBehind.set('/b', { ahead: 7, behind: 0 })
    const lastStatuses = new Map([['/a', 3], ['/b', 9]])
    const lastRunningPaths = new Set<string>()
    const listWrap = document.createElement('div')
    listWrap.innerHTML = '<div class="tasks-row" data-path="/a"></div>'
    const redraw = vi.fn(async () => {})
    const overview = vi.fn(async () => [row('/a', 0, 0), row('/b', 1, 2)])

    await refreshTaskRow({ path: '/a', branch: 'a', head: 'h', bare: false }, {
      repo: '/repo', base: 'main', state, lastStatuses, lastRunningPaths, overview, redraw,
    })

    expect(overview).toHaveBeenCalledWith('/repo', 'main')
    expect(lastStatuses.get('/a')).toBe(0)
    expect(lastStatuses.get('/b')).toBe(9)
    expect(state.aheadBehind.get('/b')).toEqual({ ahead: 7, behind: 0 })
    expect(state.aheadBehind.get('/a')).toEqual({ ahead: 0, behind: 0 })
    expect(redraw).toHaveBeenCalledTimes(1)
    expect(listWrap.querySelector('.tasks-row')).not.toBeNull()
  })

  it('answers false when the task is not in the overview, so the caller reloads', async () => {
    const done = await refreshTaskRow({ path: '/gone', branch: 'g', head: 'h', bare: false }, {
      repo: '/repo', base: 'main', state: emptyTaskState(), lastStatuses: new Map(), lastRunningPaths: new Set(),
      overview: async () => [row('/a', 0, 0)], redraw: async () => {},
    })
    expect(done).toBe(false)
  })
})
