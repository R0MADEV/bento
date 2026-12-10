// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => []) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { badgeSlots, loadTaskBadges, paintBadges } from '../../../src/panels/tasks/taskRowBadges'

const pr = { state: 'OPEN', title: 'Arreglo', url: 'u', number: 7, baseRefName: 'main', isDraft: false, mergeable: 'MERGEABLE', reviewDecision: null, statusCheckRollup: [], checks: { verdicts: [], failed: 0, pending: 0, total: 0 } }

describe('the badges of a task row', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    localStorage.setItem('bento.tasks.locale', 'es')
  })

  it('asks the shared rule which badges the row gets', async () => {
    mocks.invoke.mockResolvedValue([{ kind: 'clean' }])
    const facts = { changes: 0, ahead: 0, behind: 0, upstreamState: 'synced', upstreamBehind: 0, rebaseActive: false, backupDiffers: false }
    expect(await loadTaskBadges(facts)).toEqual([{ kind: 'clean' }])
    expect(mocks.invoke).toHaveBeenCalledWith('task_badges', { facts })
  })

  it('fills only the slots the rule names, in the words of the app', () => {
    const slots = badgeSlots()
    paintBadges(slots, [
      { kind: 'aheadBehind', ahead: 19, behind: 32 },
      { kind: 'pr', state: 'MERGED', failed: 0, pending: 0, attention: false, headline: 'state' },
      { kind: 'unpublished' },
      { kind: 'changes', count: 3 },
    ], { base: 'main', pr })
    expect(slots.aheadBehind.textContent).toBe('↑19 ↓32')
    expect(slots.aheadBehind.classList.contains('tasks-behind')).toBe(true)
    expect(slots.pr.textContent).toBe('PR fusionada')
    expect(slots.pr.className).toContain('tasks-pr-merged')
    expect(slots.upstream.textContent).toBe('sin publicar')
    expect(slots.changes.textContent).toBe('3 cambios')
    expect(slots.changes.className).toContain('tasks-badge--dirty')
    expect(slots.rebase.textContent).toBe('')
    expect(slots.backup.textContent).toBe('')
  })

  it('a clean task says so', () => {
    const slots = badgeSlots()
    paintBadges(slots, [{ kind: 'clean' }], { base: 'main' })
    expect(slots.changes.textContent).toBe('limpio')
    expect(slots.changes.className).toBe('tasks-badge')
  })

  it('a pr in trouble reads by its checks and is marked', () => {
    const slots = badgeSlots()
    paintBadges(slots, [{ kind: 'pr', state: 'OPEN', failed: 2, pending: 1, attention: true, headline: 'failed' }], { base: 'main', pr })
    expect(slots.pr.textContent).toBe('PR · 2 fallo(s)')
    expect(slots.pr.classList.contains('tasks-pr-checks-failed')).toBe(true)
    expect(slots.pr.title).toContain('Arreglo')
  })

  it('a pr says first what the core headlines, not what it works out itself', () => {
    const slots = badgeSlots()
    paintBadges(slots, [{ kind: 'pr', state: 'OPEN', failed: 2, pending: 1, attention: true, headline: 'pending' }], { base: 'main', pr })
    expect(slots.pr.textContent).toBe('PR · 1 pendiente(s)')
  })

  it('a rebase, the remote and a backup get their own slots', () => {
    const slots = badgeSlots()
    paintBadges(slots, [
      { kind: 'rebase', current: 2, total: 5 },
      { kind: 'remoteAhead', count: 4 },
      { kind: 'backup' },
    ], { base: 'main', backup: { short: 'abc123', subject: 'antes del rebase' } })
    expect(slots.rebase.textContent).toBe('rebase 2/5')
    expect(slots.upstream.textContent).toBe('remoto +4')
    expect(slots.upstream.className).toContain('tasks-upstream-badge--behind')
    expect(slots.backup.textContent).toBe('↶ respaldo')
    expect(slots.backup.title).toBe('abc123 antes del rebase')
  })

  it('painting again starts from empty slots', () => {
    const slots = badgeSlots()
    paintBadges(slots, [{ kind: 'unpublished' }, { kind: 'changes', count: 1 }], { base: 'main' })
    paintBadges(slots, [{ kind: 'clean' }], { base: 'main' })
    expect(slots.upstream.textContent).toBe('')
    expect(slots.upstream.className).toBe('')
  })
})
