// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    mocks.listeners.set(name, handler)
    return () => mocks.listeners.delete(name)
  },
}))

import { buildReviewRunsController } from '../../../src/panels/review/reviewRunsController'
import type { ReviewGroup, ReviewGroupRow } from '../../../src/panels/review/reviewGroups'
import { reviewRow } from '../../helpers/reviewRow'

const run = (id: string, overrides: Partial<ReviewGroupRow> = {}): ReviewGroupRow => reviewRow(id, { cwd: '/r', ...overrides })
const SUMMARY = { done: 0, total: 2, live: 1 }
const overviewOf = (rows: ReviewGroupRow[]) => ({ groups: groupsOf(rows), summary: SUMMARY })

function groupsOf(rows: ReviewGroupRow[]): ReviewGroup[] {
  const groups: ReviewGroup[] = []
  for (const row of rows) {
    let group = groups.find(g => g.project === row.cwd)
    if (!group) { group = { project: row.cwd, name: row.cwd.split('/').pop() ?? row.cwd, rows: [] }; groups.push(group) }
    group.rows.push(row)
  }
  return groups
}

let runs: ReviewGroupRow[] = []

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
  mocks.listeners.clear()
  runs = [run('a'), run('b', { state: 'failed', live: false, actions: ['relaunch', 'dismiss'] })]
  mocks.invoke.mockReset()
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'review_overview') return overviewOf(runs)
    if (cmd === 'review_relaunch') return { run_id: 'c', fresh: true }
    return undefined
  })
})

const rows = (element: HTMLElement) => element.querySelectorAll<HTMLElement>('.review-run-row')

async function mounted(repo = '/r') {
  const showRun = vi.fn()
  const showTerminal = vi.fn()
  const openProject = vi.fn()
  const onSummary = vi.fn()
  const controller = buildReviewRunsController({ getRepoPath: () => repo, showRun, showTerminal, openProject, onSummary })
  await vi.waitFor(() => expect(rows(controller.element).length).toBeGreaterThan(0))
  return { controller, showRun, showTerminal, openProject, onSummary }
}

describe('the reviews of every project', () => {
  it('lists every project\'s reviews, and keeps listening for changes', async () => {
    runs = [run('a'), run('z', { cwd: '/otro' })]
    const { controller } = await mounted()
    expect(mocks.invoke).toHaveBeenCalledWith('review_runs_watch')
    expect(mocks.invoke).toHaveBeenCalledWith('review_overview')
    expect(rows(controller.element)).toHaveLength(2)
    expect(controller.element.querySelectorAll('.tasks-project')).toHaveLength(2)
    mocks.listeners.get('review://overview')!({ payload: overviewOf([run('a', { state: 'done' })]) })
    expect(rows(controller.element)).toHaveLength(1)
    expect(controller.element.textContent).toContain('Terminada')
  })

  it('shows the review picked and marks it', async () => {
    const { controller, showRun, openProject } = await mounted()
    rows(controller.element)[1].click()
    expect(showRun).toHaveBeenCalledWith(expect.objectContaining({ id: 'b' }))
    expect(openProject).not.toHaveBeenCalled()
    expect(rows(controller.element)[1].classList.contains('review-run-row--active')).toBe(true)
  })

  it('opens the project of a review of another one before showing it', async () => {
    runs = [run('z', { cwd: '/otro' })]
    const { controller, showRun, openProject } = await mounted()
    rows(controller.element)[0].click()
    expect(openProject).toHaveBeenCalledWith('/otro')
    expect(showRun).toHaveBeenCalledWith(expect.objectContaining({ id: 'z' }))
  })

  it('filters the reviews as the Tasks filter does', async () => {
    const { controller } = await mounted()
    const filter = controller.element.querySelector<HTMLInputElement>('.tasks-filter-input')!
    filter.value = 'feat/b'
    filter.dispatchEvent(new Event('input'))
    expect(rows(controller.element)).toHaveLength(1)
    expect(rows(controller.element)[0].textContent).toContain('feat/b')
  })

  it('remembers a folded project', async () => {
    const { controller } = await mounted()
    controller.element.querySelector<HTMLButtonElement>('.tasks-project-toggle')!.click()
    expect(controller.element.querySelector('.tasks-project')!.classList.contains('collapsed')).toBe(true)
    const again = buildReviewRunsController({ getRepoPath: () => '/r', showRun: vi.fn() })
    await vi.waitFor(() => expect(again.element.querySelector('.tasks-project.collapsed')).not.toBeNull())
  })

  it('a review just launched is the one picked', async () => {
    const { controller, showRun } = await mounted()
    runs = [run('n'), ...runs]
    await controller.select('n')
    expect(showRun).not.toHaveBeenCalled()
    expect(rows(controller.element)[0].classList.contains('review-run-row--active')).toBe(true)
  })

  /** Picks `testId` in the row's ⋮ menu, as Tasks acts on a task. */
  const fromMenu = (item: HTMLElement, testId: string): void => {
    document.body.replaceChildren(item.closest('.review-runs-panel')!)
    item.querySelector<HTMLButtonElement>('.tasks-actions button')!.click()
    document.querySelector<HTMLButtonElement>(`.context-menu-item[data-testid="${testId}"]`)!.click()
  }

  it('stops a review on the daemon', async () => {
    const { controller } = await mounted()
    fromMenu(rows(controller.element)[0], 'review-run-stop')
    expect(mocks.invoke).toHaveBeenCalledWith('review_cancel', { id: 'a' })
  })

  it('launches one again and shows the new one', async () => {
    const { controller, showRun } = await mounted()
    runs = [run('c'), ...runs]
    fromMenu(rows(controller.element)[1], 'review-run-relaunch')
    await vi.waitFor(() => expect(showRun).toHaveBeenCalledWith(expect.objectContaining({ id: 'c' })))
    expect(mocks.invoke).toHaveBeenCalledWith('review_relaunch', { id: 'b' })
  })

  it('takes a finished one off the list', async () => {
    const { controller } = await mounted()
    fromMenu(rows(controller.element)[1], 'review-run-dismiss')
    expect(mocks.invoke).toHaveBeenCalledWith('review_dismiss', { id: 'b' })
  })

  it('stops listening once the panel closes', async () => {
    const { controller } = await mounted()
    controller.dispose()
    expect(mocks.listeners.has('review://overview')).toBe(false)
  })

  it('opens the terminal the daemon names when the row opens in one, else the report in the drawer', async () => {
    runs = [
      run('t', { in_terminal: true, task: '/r-t', terminals: ['pty-review-t-0'], opens: 'terminal', focus_terminal: 'pty-review-t-0' }),
      run('b', { in_terminal: true, task: '/r-b', terminals: ['pty-b'], opens: 'report' }),
    ]
    const { controller, showRun, showTerminal } = await mounted()
    rows(controller.element)[0].click()
    expect(showTerminal).toHaveBeenCalledWith('/r-t', 'pty-review-t-0')
    expect(showRun).toHaveBeenLastCalledWith(expect.objectContaining({ id: 't', in_terminal: true }))
    rows(controller.element)[1].click()
    expect(showRun).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'b', in_terminal: false }))
    expect(showTerminal).toHaveBeenCalledTimes(1)
  })

  it('hands on the daemon\'s summary, as it comes', async () => {
    const { onSummary } = await mounted()
    expect(onSummary).toHaveBeenLastCalledWith(SUMMARY)
    mocks.listeners.get('review://overview')!({ payload: { groups: groupsOf(runs), summary: { done: 2, total: 2, live: 0 } } })
    expect(onSummary).toHaveBeenLastCalledWith({ done: 2, total: 2, live: 0 })
  })
})
