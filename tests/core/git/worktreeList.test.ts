import { describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => []) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { filterWorktrees, groupWorktreesByRepo } from '../../../src/core/git/worktreeList'
import type { Worktree } from '../../../src/core/git/worktree'

const wt = (over: Partial<Worktree> = {}): Worktree =>
  ({ path: '/repo/wt', branch: 'main', head: 'abc', ...over } as Worktree)

const paths = (rows: Worktree[]): string[] => rows.map(r => r.path)

const TREES = [
  wt({ path: '/repo/feature-login', branch: 'feat/login' }),
  wt({ path: '/repo/fix-redirect', branch: 'fix/redirect' }),
  wt({ path: '/other/main', branch: 'main' }),
]

describe('filterWorktrees', () => {
  // The rule (branch or path contains the query, ignoring case) is
  // `bento_review::task_badges::matches_filter`, shared with the CLI.
  it('asks the shared rule with each branch and path, and keeps the order', async () => {
    mocks.invoke.mockResolvedValue([2, 0])
    expect(paths(await filterWorktrees(TREES, 'e'))).toEqual(['/repo/feature-login', '/other/main'])
    expect(mocks.invoke).toHaveBeenCalledWith('task_filter', {
      tasks: [['feat/login', '/repo/feature-login'], ['fix/redirect', '/repo/fix-redirect'], ['main', '/other/main']],
      query: 'e',
    })
  })

  it('sends a detached worktree without a branch', async () => {
    mocks.invoke.mockResolvedValue([0])
    const detached = [wt({ path: '/repo/detached', branch: undefined })]
    expect(paths(await filterWorktrees(detached, 'detached'))).toEqual(['/repo/detached'])
    expect(mocks.invoke).toHaveBeenLastCalledWith('task_filter', { tasks: [[null, '/repo/detached']], query: 'detached' })
  })

  it('can match nothing', async () => {
    mocks.invoke.mockResolvedValue([])
    expect(await filterWorktrees(TREES, 'nothing here')).toEqual([])
  })
})

describe('groupWorktreesByRepo', () => {
  const repoOf = new Map([
    ['/repo/feature-login', '/repo'],
    ['/repo/fix-redirect', '/repo'],
    ['/other/main', '/other'],
  ])

  it('buckets each worktree under its repo', () => {
    const groups = groupWorktreesByRepo(TREES, repoOf, '/fallback')
    expect([...groups.keys()]).toEqual(['/repo', '/other'])
    expect(paths(groups.get('/repo')!)).toEqual(['/repo/feature-login', '/repo/fix-redirect'])
  })

  it('falls back for a worktree with no recorded repo', () => {
    const groups = groupWorktreesByRepo([wt({ path: '/stray' })], new Map(), '/fallback')
    expect([...groups.keys()]).toEqual(['/fallback'])
  })

  it('keeps repos in the order they first appear', () => {
    const reversed = [TREES[2], TREES[0]]
    expect([...groupWorktreesByRepo(reversed, repoOf, '/fallback').keys()]).toEqual(['/other', '/repo'])
  })

  it('keeps the worktree order inside each repo', () => {
    const groups = groupWorktreesByRepo([TREES[1], TREES[0]], repoOf, '/fallback')
    expect(paths(groups.get('/repo')!)).toEqual(['/repo/fix-redirect', '/repo/feature-login'])
  })

  it('groups nothing into nothing', () => {
    expect(groupWorktreesByRepo([], repoOf, '/fallback').size).toBe(0)
  })
})
