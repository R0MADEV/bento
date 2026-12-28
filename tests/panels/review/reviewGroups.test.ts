import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { asOverview, filterReviewGroups, runActivity, type ReviewGroup } from '../../../src/panels/review/reviewGroups'
import { reviewRow as row } from '../../helpers/reviewRow'

function groups(): ReviewGroup[] {
  return [
    { project: '/r/deitu', name: 'deitu', rows: [row('login'), row('pagos', { agents: 'codex' })] },
    { project: '/r/ivoz', name: 'ivoz', rows: [row('PROVIDER-1', { cwd: '/r/ivoz' })] },
  ]
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('the reviews by project', () => {
  it('keep every group when nothing is filtered', () => {
    expect(filterReviewGroups(groups(), '  ')).toEqual(groups())
  })

  it('keep only the reviews whose branch, agents or project match, case aside', () => {
    const found = filterReviewGroups(groups(), 'PAGOS')
    expect(found.map(group => [group.name, group.rows.map(r => r.id)])).toEqual([['deitu', ['pagos']]])
    expect(filterReviewGroups(groups(), 'codex')[0].rows.map(r => r.id)).toEqual(['pagos'])
    expect(filterReviewGroups(groups(), 'ivoz').map(group => group.name)).toEqual(['ivoz'])
  })

  it('say what the agent in its terminal is doing, while one is open', () => {
    expect(runActivity(row('a', { activity: 'working' }))).toBe('trabajando')
    expect(runActivity(row('a', { activity: 'waiting' }))).toBe('esperándote')
    expect(runActivity(row('a', { activity: 'idle' }))).toBeNull()
    expect(runActivity(row('a'))).toBeNull()
  })

  it('match the folder of the task they are done in, as the daemon names it', () => {
    const named: ReviewGroup[] = [{ project: '/r/deitu', name: 'deitu', rows: [row('a', { folder: 'deitu-login' }), row('b')] }]
    expect(filterReviewGroups(named, 'LOGIN')[0].rows.map(r => r.id)).toEqual(['a'])
  })
})

describe('what the daemon answers for the list', () => {
  it('is its groups and its summary', () => {
    const summary = { done: 1, total: 2, live: 1 }
    expect(asOverview({ groups: groups(), summary })).toEqual({ groups: groups(), summary })
  })

  it('is an empty list without a summary when it is not one (an older daemon)', () => {
    expect(asOverview(undefined)).toEqual({ groups: [], summary: null })
    expect(asOverview({ groups: 'roto', summary: null })).toEqual({ groups: [], summary: null })
    expect(asOverview({ groups: groups() })).toEqual({ groups: groups(), summary: null })
  })
})
