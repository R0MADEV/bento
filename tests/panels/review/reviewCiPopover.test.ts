// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/plugin-shell', () => ({ open: vi.fn(async () => {}) }))

import { showReviewCiPopover } from '../../../src/panels/review/reviewCiPopover'

// What each check is called and how it is doing are the core's
// (`bento_review::pr_checks`): the popover only paints them.
describe('the CI popover', () => {
  it('paints each check by the name and verdict the core gives', () => {
    const root = document.createElement('div')
    const anchor = document.createElement('span')
    root.append(anchor)
    document.body.append(root)

    showReviewCiPopover(root, {
      checks: [{ targetUrl: 'https://ci/1' }, {}, {}],
      report: { verdicts: ['failed', 'pending', 'passed'], names: ['build', 'deploy', ''], failed: 1, pending: 1, total: 3 },
    }, anchor)

    const rows = [...root.querySelectorAll('.review-ci-check')].map(row => row.textContent)
    expect(rows).toEqual(['✗build', '⟳deploy', '✓Check'])
    expect(root.querySelector('.review-ci-check-icon')?.classList.contains('ci-fail')).toBe(true)
  })
})
