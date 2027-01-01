// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }))
vi.mock('../../../src/core/git/taskRepos', () => ({ loadTaskRepos: vi.fn(async () => {}), taskRepos: () => ['/r/aps'] }))

import { buildReviewWorktrees } from '../../../src/panels/review/reviewWorktrees'
import { requestReview } from '../../../src/core/review/openRequests'

const worktree = { path: '/r/aps.worktrees/APS-1066', branch: 'APS-1066-php-8-4-trixie', head: 'abc', bare: false, isMain: false, origin: 'review' }

// A review worktree whose stack was started by hand still had to be typed
// into "Rama o PR a revisar…" before ★ could review it: picking its row is
// what chooses its project and branch now.
describe('review worktrees list', () => {
  it('chooses the worktree\'s project and branch when its row is picked', async () => {
    invokeMock.mockResolvedValue([worktree])
    const pick = vi.fn()
    const list = buildReviewWorktrees({ projects: () => ['/r/aps'], openPage: vi.fn(), openEnvironment: vi.fn(), pick })
    await list.refresh()
    const text = list.element.querySelector('.review-worktree-text') as HTMLElement
    text.click()
    expect(pick).toHaveBeenCalledWith('/r/aps', 'APS-1066-php-8-4-trixie')
    list.dispose()
  })

  it('leaves the choice alone when one of the row\'s buttons is pressed', async () => {
    invokeMock.mockResolvedValue([worktree])
    const pick = vi.fn()
    const openPage = vi.fn()
    const list = buildReviewWorktrees({ projects: () => ['/r/aps'], openPage, openEnvironment: vi.fn(), pick })
    await list.refresh()
    const buttons = list.element.querySelectorAll('.review-worktree button')
    ;(buttons[1] as HTMLElement).click()
    expect(openPage).toHaveBeenCalled()
    expect(pick).not.toHaveBeenCalled()
    list.dispose()
  })

  it('picks the branch of a task handed over from Tasks, in its project, until it is closed', async () => {
    invokeMock.mockResolvedValue([])
    const pick = vi.fn()
    const list = buildReviewWorktrees({ projects: () => ['/r/aps'], openPage: vi.fn(), openEnvironment: vi.fn(), pick })
    requestReview({ project: '/r/aps', branch: 'feat/login' })
    expect(pick).toHaveBeenCalledWith('/r/aps', 'feat/login')
    list.dispose()
    const next = vi.fn()
    const other = buildReviewWorktrees({ projects: () => ['/r/aps'], openPage: vi.fn(), openEnvironment: vi.fn(), pick: next })
    requestReview({ project: '/r/aps', branch: 'feat/other' })
    expect(pick).toHaveBeenCalledTimes(1)
    expect(next).toHaveBeenCalledWith('/r/aps', 'feat/other')
    other.dispose()
  })
})
