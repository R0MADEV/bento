import { describe, expect, it, vi } from 'vitest'
import { loadReposInStages } from '../../../src/panels/tasks/multiRepoLoad'
import type { Worktree } from '../../../src/core/git/worktree'

const wt = (path: string, branch: string): Worktree => ({ path, branch, head: 'h', bare: false }) as Worktree

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { promise, resolve }
}

const settle = async () => { for (let index = 0; index < 20; index += 1) await Promise.resolve() }

// With several repos the list stayed on "Loading…" until every repo, every
// overview and every Jira lookup had answered, and each repo asked for its
// base and then, only then, for its worktrees.
describe('loading the tasks of several repos', () => {
  it('asks each repo for its base and worktrees at once, and every repo at once', async () => {
    const asked: string[] = []
    const never = new Promise<never>(() => {})
    void loadReposInStages(['a', 'b'], {
      defaultBranch: repo => { asked.push(`base ${repo}`); return never },
      worktrees: repo => { asked.push(`worktrees ${repo}`); return never },
      overview: () => never,
      issue: () => never,
      showRows: () => {},
      showOverview: () => {},
      showIssues: () => {},
    })
    await settle()
    expect(asked.sort()).toEqual(['base a', 'base b', 'worktrees a', 'worktrees b'])
  })

  it('shows the rows once worktrees are known, before any overview or issue', async () => {
    const overview = deferred<unknown[]>()
    const showRows = vi.fn()
    const showOverview = vi.fn()
    void loadReposInStages(['a'], {
      defaultBranch: async () => 'main',
      worktrees: async () => [wt('/a', 'main')],
      overview: () => overview.promise,
      issue: () => new Promise(() => {}),
      showRows,
      showOverview,
      showIssues: () => {},
    })
    await settle()
    expect(showRows).toHaveBeenCalledWith([{ repo: 'a', base: 'main', worktrees: [wt('/a', 'main')] }])
    expect(showOverview).not.toHaveBeenCalled()

    overview.resolve([{ path: '/a' }])
    await settle()
    expect(showOverview).toHaveBeenCalledWith([{ path: '/a' }])
  })

  it('asks Jira for at most four branches at a time, and shows them once all answered', async () => {
    let running = 0
    let most = 0
    const showIssues = vi.fn()
    const worktrees = Array.from({ length: 10 }, (_, index) => wt(`/w${index}`, `b${index}`))
    await loadReposInStages(['a'], {
      defaultBranch: async () => 'main',
      worktrees: async () => worktrees,
      overview: async () => [],
      issue: async () => { running += 1; most = Math.max(most, running); await Promise.resolve(); running -= 1 },
      showRows: () => {},
      showOverview: () => {},
      showIssues,
    })
    expect(most).toBeLessThanOrEqual(4)
    expect(showIssues).toHaveBeenCalledTimes(1)
  })

  it('a repo whose overview fails still shows the others', async () => {
    const showOverview = vi.fn()
    await loadReposInStages(['a', 'b'], {
      defaultBranch: async () => 'main',
      worktrees: async repo => [wt(`/${repo}`, 'main')],
      overview: async repo => { if (repo === 'a') throw new Error('no daemon'); return [{ path: '/b' }] },
      issue: async () => {},
      showRows: () => {},
      showOverview,
      showIssues: () => {},
    })
    expect(showOverview).toHaveBeenCalledWith([{ path: '/b' }])
  })
})
