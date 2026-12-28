// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { renderReviewSummary } from '../../../src/panels/review/reviewSummary'

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('the bars at the foot, as Tasks sums its tasks up', () => {
  it('paints the daemon\'s count as Tasks paints its bars', () => {
    const bars = renderReviewSummary({ done: 2, total: 5, live: 1 })
    expect(bars).toHaveLength(2)
    expect(bars[0].querySelector('.tasks-progress-label')!.textContent).toBe('TERMINADAS')
    expect(bars[0].querySelector('.tasks-progress-stat')!.textContent).toBe('2/5 · 40%')
    expect(bars[1].querySelector('.tasks-progress-label')!.textContent).toBe('EN CURSO')
    expect(bars[1].querySelector('.tasks-progress-stat')!.textContent).toBe('1/5 · 20%')
  })

  it('with no reviews, or no count from the daemon, says nothing rather than 0/0', () => {
    expect(renderReviewSummary({ done: 0, total: 0, live: 0 })).toEqual([])
    expect(renderReviewSummary(null)).toEqual([])
  })
})
