import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { isLive, runActions, runProgress, runTitle, type ReviewRunInfo } from '../../../src/panels/review/reviewRuns'

function run(overrides: Partial<ReviewRunInfo> = {}): ReviewRunInfo {
  return {
    id: '1', cwd: '/r', base: 'main', branch: 'feat/a', agents: 'claude', state: 'running',
    stage: null, synthesis: false, error: null, started_at: 1, ended_at: null, ...overrides,
  }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('a review in the list', () => {
  it('is named by its branch, or as the uncommitted changes', () => {
    expect(runTitle(run())).toBe('feat/a')
    expect(runTitle(run({ branch: null }))).toBe('Cambios sin commit')
  })

  it('says where it is: which stage of how many and with whom, or verifying', () => {
    expect(runProgress(run({ stage: { index: 2, total: 3, agent: 'claude' } }))).toBe('2/3 · claude')
    expect(runProgress(run({ stage: { index: 3, total: 3, agent: 'codex' }, synthesis: true }))).toBe('Verificando')
    expect(runProgress(run({ state: 'queued' }))).toBe('En cola')
    expect(runProgress(run())).toBe('Preparando')
  })

  it('says how it ended', () => {
    expect(runProgress(run({ state: 'done' }))).toBe('Terminada')
    expect(runProgress(run({ state: 'failed' }))).toBe('Falló')
    expect(runProgress(run({ state: 'cancelled' }))).toBe('Cancelada')
    expect(runProgress(run({ state: 'interrupted' }))).toBe('Interrumpida')
  })

  it('offers stopping while it runs, launching again when it did not finish, removing once ended', () => {
    expect(runActions(run({ state: 'queued' }))).toEqual(['stop'])
    expect(runActions(run())).toEqual(['stop'])
    expect(runActions(run({ state: 'done' }))).toEqual(['dismiss'])
    expect(runActions(run({ state: 'failed' }))).toEqual(['relaunch', 'dismiss'])
    expect(runActions(run({ state: 'cancelled' }))).toEqual(['relaunch', 'dismiss'])
    expect(runActions(run({ state: 'interrupted' }))).toEqual(['relaunch', 'dismiss'])
  })

  it('is live while queued or running', () => {
    expect(isLive(run({ state: 'queued' }))).toBe(true)
    expect(isLive(run())).toBe(true)
    expect(isLive(run({ state: 'done' }))).toBe(false)
  })
})
