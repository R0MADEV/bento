import type { Worktree } from '../../core/git/worktree'
import { mapWithConcurrency } from '../../core/git/rebaseWorkflow'

export interface RepoTasks {
  repo: string
  base: string
  worktrees: Worktree[]
}

export interface RepoLoadSteps<Row> {
  defaultBranch: (repo: string) => Promise<string>
  worktrees: (repo: string) => Promise<Worktree[]>
  overview: (repo: string, base: string) => Promise<Row[]>
  issue: (worktree: Worktree) => Promise<void>
  showRows: (repos: RepoTasks[]) => void | Promise<void>
  showOverview: (rows: Row[]) => void | Promise<void>
  showIssues: () => void | Promise<void>
}

// Several repos' tasks, drawn in stages: the rows as soon as every repo says
// which worktrees it has, then what the core says of them, then the Jira
// issues. Before, the list stayed on "Loading…" until all of it had answered,
// and each repo asked for its base and only then for its worktrees.
const ISSUES_AT_ONCE = 4

export async function loadReposInStages<Row>(repos: string[], steps: RepoLoadSteps<Row>): Promise<void> {
  const data = await Promise.all(repos.map(async repo => {
    const [base, worktrees] = await Promise.all([steps.defaultBranch(repo), steps.worktrees(repo)])
    return { repo, base, worktrees }
  }))
  await steps.showRows(data)
  const allWorktrees: Worktree[] = []
  for (const repo of data) allWorktrees.push(...repo.worktrees)
  const issues = mapWithConcurrency(allWorktrees, ISSUES_AT_ONCE, worktree => steps.issue(worktree).catch(() => {}))
  const overviews = await Promise.all(data.map(({ repo, base }) => steps.overview(repo, base).catch(() => [] as Row[])))
  await steps.showOverview(overviews.flat())
  await issues
  await steps.showIssues()
}
