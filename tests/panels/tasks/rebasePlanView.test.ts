// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { buildRebasePlanPreview, rebaseWarnings, type RebaseRow } from '../../../src/panels/tasks/RebasePlanView'
import { makeLocalStorage } from '../../helpers/localStorage'

const [A, B] = ['a'.repeat(40), 'b'.repeat(40)]
const row = (hash: string, action: RebaseRow['action'], subject: string): RebaseRow => ({ action, hash, short: hash.slice(0, 7), subject, newTitle: null })
const counts = { resulting: 1, combined: 1, dropped: 0, edited: 0 }

describe('rebase plan view', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    localStorage.setItem('bento.tasks.locale', 'en')
  })

  it('renders what the core says comes out of the plan and where each commit goes', () => {
    const view = buildRebasePlanPreview(
      [row(A, 'pick', 'base'), row(B, 'fixup', 'fix')],
      { ...counts, targets: [null, A], warnings: [] },
    )
    expect(view.textContent).toContain('Expected result: 1 commits')
    expect(view.textContent).toContain('Keep aaaaaaa · base')
    expect(view.textContent).toContain('bbbbbbb → aaaaaaa')
    expect(view.querySelector('.tasks-conflict-warning')).toBeNull()
  })

  it('shows a renamed commit with its new title', () => {
    const renamed = { ...row(A, 'reword', 'old'), newTitle: 'new' }
    const view = buildRebasePlanPreview([renamed], { ...counts, targets: [null], warnings: [] })
    expect(view.textContent).toContain('Rename aaaaaaa · new')
  })

  it("puts the core's warnings in the user's language", () => {
    const warnings = rebaseWarnings([row(B, 'fixup', 'fix')], [{ kind: 'noTarget', hash: B }, { kind: 'dropsEverything' }])
    expect(warnings).toBe('bbbbbbb has no earlier commit to go into. The plan would drop every commit of the task.')
  })
})
