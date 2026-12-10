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
})
