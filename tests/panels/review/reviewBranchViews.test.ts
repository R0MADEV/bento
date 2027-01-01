// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

import { noticeIn } from '../../../src/panels/review/reviewBranchViews'

// Pressing 🌐 or the environment button with no branch chosen piled up one
// "Elige una rama primero" per press over the diff.
describe('the notice over the diff', () => {
  it('replaces the one said before instead of piling up', () => {
    const view = document.createElement('div')
    view.append(Object.assign(document.createElement('div'), { className: 'review-no-changes', textContent: 'Selecciona una rama' }))
    const tell = noticeIn(view)
    tell('Elige una rama primero')
    tell('Elige una rama primero')
    const notices = view.querySelectorAll('.review-error')
    expect(notices.length).toBe(1)
    expect(view.firstElementChild?.textContent).toBe('Elige una rama primero')
    expect(view.querySelector('.review-no-changes')).not.toBeNull()
  })
})
