import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import {
  forgetReviewReport,
  reportWasDeleted,
  runProgress,
  runTitle,
  startReviewRun,
  type ReviewRunInfo,
} from '../../../src/panels/review/reviewRuns'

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

})

describe('the requests to the daemon', () => {
  beforeEach(() => { mocks.invoke.mockReset() })

  it('launches a review in terminals of the branch\'s task', async () => {
    mocks.invoke.mockResolvedValueOnce({ run_id: 'r-1', fresh: true })
    const started = await startReviewRun({ cwd: '/r', base: 'main', branch: 'feat/a', agents: ['claude'], context: 'ctx' })
    expect(started.run_id).toBe('r-1')
    expect(mocks.invoke).toHaveBeenCalledWith('review_start', { cwd: '/r', base: 'main', branch: 'feat/a', agents: ['claude'], context: 'ctx', inTerminal: true })
  })

  it('deletes a report and remembers it was deleted, not that it never was', async () => {
    expect(reportWasDeleted('r-9')).toBe(false)
    await forgetReviewReport('r-9')
    expect(mocks.invoke).toHaveBeenCalledWith('review_forget_report', { id: 'r-9' })
    expect(reportWasDeleted('r-9')).toBe(true)
  })

  it('does not take a report the daemon refused to delete for deleted', async () => {
    mocks.invoke.mockRejectedValueOnce(new Error('live'))
    await expect(forgetReviewReport('r-10')).rejects.toThrow('live')
    expect(reportWasDeleted('r-10')).toBe(false)
  })
})
