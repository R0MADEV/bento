// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { reviewSummary, renderReviewSummary } from '../../../src/panels/review/reviewSummary'
import type { ReviewGroup, ReviewGroupRow } from '../../../src/panels/review/reviewGroups'

function row(id: string, state: ReviewGroupRow['state']): ReviewGroupRow {
  return { id, cwd: '/r/deitu', base: 'main', branch: `feat/${id}`, agents: 'claude', state, stage: null, synthesis: false, error: null, started_at: 1, ended_at: null, activity: null }
}

const groups = (): ReviewGroup[] => [
  { project: '/r/deitu', name: 'deitu', rows: [row('a', 'running'), row('b', 'done'), row('c', 'failed')] },
  { project: '/r/ivoz', name: 'ivoz', rows: [row('d', 'done'), row('e', 'queued')] },
]

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('the bars at the foot, as Tasks sums its tasks up', () => {
  it('counts the finished reviews and those under way, of every project', () => {
    expect(reviewSummary(groups())).toEqual({ done: { done: 2, total: 5 }, running: { done: 2, total: 5 } })
  })

  it('paints them as Tasks paints its bars', () => {
    const bars = renderReviewSummary(groups())
    expect(bars).toHaveLength(2)
    expect(bars[0].querySelector('.tasks-progress-label')!.textContent).toBe('TERMINADAS')
    expect(bars[0].querySelector('.tasks-progress-stat')!.textContent).toBe('2/5 · 40%')
    expect(bars[1].querySelector('.tasks-progress-label')!.textContent).toBe('EN CURSO')
  })

  it('with no reviews says nothing rather than 0/0', () => {
    expect(renderReviewSummary([{ project: '/r', name: 'r', rows: [] }])).toEqual([])
  })
})
