// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async () => null as unknown), askAboutReview: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('../../../src/ui/askAi', () => ({ askAboutReview: mocks.askAboutReview }))

import { buildReviewDrawerActions } from '../../../src/panels/review/reviewDrawerActions'

const SAVED = {
  content: '# Hallazgos', commit: 'abc1234567', branch: 'feat/x',
  session_id: null, session_agent: null, run_id: 'run-5',
}

function setup(over: { movedOn?: boolean } = {}) {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'en')
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'review_checkpoint_get') return SAVED
    // Whether the branch moved on is the core's (`checkpoints::moved_on_since`).
    if (cmd === 'review_moved_on') return over.movedOn ?? false
    return null
  })
  const dom = {
    reviewDrawer: document.createElement('aside'),
    reviewDrawerMeta: document.createElement('span'),
    reviewDrawerBody: document.createElement('div'),
    diffView: document.createElement('div'),
  }
  const actions = buildReviewDrawerActions(dom, {
    getRepoPath: () => '/repo',
    getSelectedBranch: () => 'feat/x',
  })
  return { dom, actions }
}

describe('reopening a saved review', () => {
  beforeEach(() => { mocks.askAboutReview.mockReset() })

  it('warns that the branch moved since it was made', async () => {
    const { dom, actions } = setup({ movedOn: true })

    await actions.openSavedReview()

    // The report is drawn right away; the warning comes in once the sha resolves, so
    // reading does not wait on a git call.
    await vi.waitFor(() =>
      expect(dom.reviewDrawerBody.querySelector('.review-stale')?.textContent).toContain('abc1234'))
  })

  it('does not warn when the review is for the current commit', async () => {
    const { dom, actions } = setup({ movedOn: false })

    await actions.openSavedReview()

    expect(dom.reviewDrawerBody.querySelector('.review-stale')).toBeNull()
    expect(dom.reviewDrawerBody.textContent).toContain('Hallazgos')
  })

  it('readies the follow-up chat on that saved run without popping it open', async () => {
    const { actions } = setup()

    await actions.openSavedReview()

    expect(mocks.askAboutReview).toHaveBeenCalledWith(expect.objectContaining({
      content: '# Hallazgos', repoPath: '/repo', branch: 'feat/x', runId: 'run-5',
    }), { open: false })
  })
})
