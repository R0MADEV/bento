import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { filterReviewGroups, runActivity, runFolder, type ReviewGroup, type ReviewGroupRow } from '../../../src/panels/review/reviewGroups'

function row(id: string, overrides: Partial<ReviewGroupRow> = {}): ReviewGroupRow {
  return {
    id, cwd: '/r/deitu', base: 'main', branch: `feat/${id}`, agents: 'claude', state: 'running',
    stage: null, synthesis: false, error: null, started_at: 1, ended_at: null, activity: null, ...overrides,
  }
}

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

  it('show the folder of the task they are done in, short', () => {
    expect(runFolder(row('a', { task: '/Users/me/work/deitu-login/' }))).toBe('work/deitu-login')
    expect(runFolder(row('a'))).toBe('')
  })
})
