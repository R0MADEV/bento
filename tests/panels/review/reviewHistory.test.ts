// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { buildReviewHistory, formatCheckpointRow } from '../../../src/panels/review/reviewHistory'

function setup() {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'en')
}

const meta = (over: Record<string, unknown> = {}) => ({
  base: 'main', saved_at: '2026-08-27T09:05:00Z', branch: 'feat/x', about: 'feat/x', run_id: 'run-1', resumable: true, ...over,
})

describe('the desktop review history', () => {
  it('reads each review by when it was made and what it is about', () => {
    setup()
    expect(formatCheckpointRow(meta())).toBe('27/08 09:05 · feat/x')
  })

  it('names the review by what the core says it covers, not by its branch', () => {
    setup()
    // `checkpoints::about_of` decides it.
    expect(formatCheckpointRow(meta({ about: 'main' }))).toBe('27/08 09:05 · main')
  })

  it('leaves the date as is if it does not have the shape the store writes', () => {
    setup()
    expect(formatCheckpointRow(meta({ saved_at: 'hace un rato' }))).toBe('hace un rato · feat/x')
  })

  it("opens the review you click, not the branch's latest", () => {
    setup()
    const onOpen = vi.fn()
    const list = buildReviewHistory([meta({ run_id: 'run-1' }), meta({ run_id: 'run-2' })], { onOpen, onDelete: vi.fn() })

    list.querySelectorAll<HTMLButtonElement>('.review-history-open')[1]?.click()

    expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ run_id: 'run-2' }))
  })

  it('says which ones can still be asked about', () => {
    setup()
    const list = buildReviewHistory([meta({ resumable: false })], { onOpen: vi.fn(), onDelete: vi.fn() })

    // Listing as resumable one that is not is worse than saying so.
    expect(list.querySelector('.review-history-resumable')).toBeNull()
    expect(buildReviewHistory([meta()], { onOpen: vi.fn(), onDelete: vi.fn() })
      .querySelector('.review-history-resumable')).not.toBeNull()
  })

  it('deletes the one you click', () => {
    setup()
    const onDelete = vi.fn()
    const list = buildReviewHistory([meta({ run_id: 'run-1' })], { onOpen: vi.fn(), onDelete })

    list.querySelector<HTMLButtonElement>('.review-history-delete')!.click()

    expect(onDelete).toHaveBeenCalledWith(expect.objectContaining({ run_id: 'run-1' }))
  })

  it('with no saved reviews it says so instead of leaving the gap empty', () => {
    setup()
    const list = buildReviewHistory([], { onOpen: vi.fn(), onDelete: vi.fn() })

    expect(list.textContent).toContain('No saved review')
  })
})

describe('a code review whose code has since moved', () => {
  it('says so in its row', () => {
    setup()
    expect(formatCheckpointRow(meta({ stale: true }))).toContain('out of date')
  })

  it('and does not say so when it is up to date', () => {
    setup()
    expect(formatCheckpointRow(meta({ stale: false }))).not.toContain('out of date')
  })
})
