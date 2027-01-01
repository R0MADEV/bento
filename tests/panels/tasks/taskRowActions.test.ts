// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-shell', () => ({ open: vi.fn() }))

import { taskRowActions } from '../../../src/panels/tasks/TaskRowActions'
import { taskT } from '../../../src/panels/tasks/i18n'

function menu(isMain: boolean, branch: string | null, sendToReview = vi.fn()) {
  const noop = (): void => {}
  const items = taskRowActions({
    worktree: { path: '/r/aps.worktrees/feat', branch, head: 'abc', bare: false, isMain, origin: 'task' } as never,
    row: document.createElement('div'), isMain, baseBranch: 'main', ahead: 0, hasPr: false, issue: false, pr: null, backup: undefined, rebase: undefined,
    selectRow: noop, showRebasePaused: noop, showChanges: noop, showHistory: noop, showGraph: noop, showInteractiveRebase: noop, showTerminal: noop,
    showPrDetails: noop, showReset: noop, showBackups: noop, showOperations: noop, isolateDocker: noop, prepareDevcontainer: noop, runSync: noop,
    copyBranch: noop, openWeb: noop, openJira: noop, changeJiraStatus: noop, push: noop, createPr: noop, restoreBackup: noop, rename: noop,
    deleteTask: noop, setBase: noop, reload: noop, sendToReview,
  })
  return { items, sendToReview }
}

// A task done goes to Tech Review as it is: same worktree, same environment,
// nothing moved or deleted. Its review is prepared, not launched.
describe('task actions', () => {
  it('a task with its branch can be handed to Tech Review', () => {
    const { items, sendToReview } = menu(false, 'feat/login')
    const item = items.find(each => each.label === taskT('sendToReview'))
    expect(item).toBeDefined()
    item?.onClick?.()
    expect(sendToReview).toHaveBeenCalled()
  })

  it('main, or a worktree without a branch, is not', () => {
    expect(menu(true, 'main').items.find(each => each.label === taskT('sendToReview'))).toBeUndefined()
    expect(menu(false, null).items.find(each => each.label === taskT('sendToReview'))).toBeUndefined()
  })
})
