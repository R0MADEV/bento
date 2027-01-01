import { describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { selectedBranchWorktree } from '../../../src/panels/review/reviewBranchWorktree'

// Tech Review sent the user to Tasks for a branch without a worktree: it asks
// the daemon for the branch's own review worktree instead (made when needed).
describe('the worktree of the branch under review', () => {
  it('is the daemon\'s for the branch, made when it has none', async () => {
    const made = { path: '/r/app.worktrees/feat-look', branch: 'feat/look', head: 'abc', bare: false, isMain: false, origin: 'review' }
    invokeMock.mockResolvedValueOnce(made)
    const told: string[] = []
    const worktree = await selectedBranchWorktree({ getRepoPath: () => '/r/app', getSelectedBranch: () => 'feat/look', tell: text => told.push(text) })
    expect(worktree).toEqual(made)
    expect(invokeMock).toHaveBeenCalledWith('review_worktree', { repo: '/r/app', branch: 'feat/look' })
    expect(told).toEqual([])
  })

  it('says what is missing, or why it could not be made', async () => {
    const told: string[] = []
    const tell = (text: string): void => { told.push(text) }
    expect(await selectedBranchWorktree({ getRepoPath: () => '', getSelectedBranch: () => 'x', tell })).toBeNull()
    expect(await selectedBranchWorktree({ getRepoPath: () => '/r/app', getSelectedBranch: () => null, tell })).toBeNull()
    invokeMock.mockRejectedValueOnce('la rama x no existe ni en local ni en origin')
    expect(await selectedBranchWorktree({ getRepoPath: () => '/r/app', getSelectedBranch: () => 'x', tell })).toBeNull()
    expect(told.length).toBe(3)
    expect(told[2]).toContain('no existe')
  })
})
