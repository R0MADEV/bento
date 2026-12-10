import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { commitFilesRaw, recommendationMap, taskGit } from '../../../src/panels/tasks/taskGitClient'

describe('task Git typed adapters', () => {
  beforeEach(() => { invoke.mockReset() })

  it('converts typed commit files only at the legacy diff helper boundary', () => {
    expect(commitFilesRaw([
      { status: 'M', paths: ['src/a.ts'] },
      { status: 'R100', paths: ['old.ts', 'new.ts'] },
    ])).toBe('M\tsrc/a.ts\nR100\told.ts\tnew.ts')
  })

  it('indexes typed recommendations by commit hash', () => {
    expect(recommendationMap([{ hash: 'abc', score: 2, files: ['a.ts'] }]).get('abc'))
      .toEqual({ score: 2, files: ['a.ts'] })
  })

  // The core counts them (`bento_review::tasks::ahead_behind_of`); the app takes the numbers.
  it('takes the commits ahead and behind as the core counts them', async () => {
    invoke.mockResolvedValue({ ahead: 2, behind: 3 })

    expect(await taskGit.aheadBehind('/r/task', 'main')).toEqual({ ahead: 2, behind: 3 })
    expect(invoke).toHaveBeenCalledWith('git_ahead_behind', { path: '/r/task', base: 'main' })
  })

  it('counts nothing when there is no base on origin to count against', async () => {
    invoke.mockRejectedValue(new Error('no origin/main'))

    expect(await taskGit.aheadBehind('/r/task', 'main')).toEqual({ ahead: 0, behind: 0 })
  })

  // Filed by the core (`bento_review::operations`), next to what the CLI did to the same task.
  it('files and reads what was done to a task in the core, by its folder', async () => {
    const pushed = { timestamp: 1, operation: 'push', status: 'error', detail: 'rejected' }
    invoke.mockResolvedValue([pushed])

    await taskGit.recordOperation('/r/task', 'push', 'error', 'rejected')
    expect(invoke).toHaveBeenLastCalledWith('git_operation_record', { path: '/r/task', operation: 'push', status: 'error', detail: 'rejected' })
    expect(await taskGit.operations('/r/task')).toEqual([pushed])
    expect(invoke).toHaveBeenLastCalledWith('git_operations', { path: '/r/task' })
    await taskGit.clearOperations('/r/task')
    expect(invoke).toHaveBeenLastCalledWith('git_operations_clear', { path: '/r/task' })
  })

  it('does not fail what git already did when the log cannot be written', async () => {
    invoke.mockRejectedValue(new Error('disk full'))

    await expect(taskGit.recordOperation('/r/task', 'push', 'success', 'origin')).resolves.toBeUndefined()
  })

  // Planned and run by the core (`bento_review::rebase_plan`), new titles included.
  it('previews and starts a rebase from the plan itself', async () => {
    const plan = [{ action: 'reword' as const, hash: 'abc', newTitle: 'feat: x' }]
    await taskGit.rebasePreview(plan)
    expect(invoke).toHaveBeenLastCalledWith('git_rebase_preview', { plan })
    await taskGit.startRebase('/r/task', 'main', plan)
    expect(invoke).toHaveBeenLastCalledWith('git_rebase_start', { path: '/r/task', base: 'main', plan })
  })
})
