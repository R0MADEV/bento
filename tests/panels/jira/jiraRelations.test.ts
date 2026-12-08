// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { renderRelations } from '../../../src/panels/jira/jiraRelations'
import type { Relations } from '../../../src/generated/bindings/Relations'
import type { LinkedIssue } from '../../../src/generated/bindings/LinkedIssue'

const linked = (key: string, status = 'Por hacer'): LinkedIssue =>
  ({ key, summary: `about ${key}`, status, statusCategory: 'new', type: 'Tarea' })

const none: Relations = { parent: null, subtasks: [], links: [], children: [], isEpic: false }

describe('the relations of an issue in the drawer', () => {
  it('shows nothing when the issue has none', () => {
    expect(renderRelations(none, vi.fn())).toEqual([])
  })

  it('shows the epic, sub-tasks, links and the issues of an epic, each opening its issue', () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    const open = vi.fn()
    const relations: Relations = {
      parent: linked('EPIC-1'),
      subtasks: [linked('SUB-1')],
      links: [{ relation: 'blocks', issue: linked('L-1') }],
      children: [linked('CH-1')],
      isEpic: true,
    }
    const root = document.createElement('div')
    root.append(...renderRelations(relations, open))

    const rows = [...root.querySelectorAll<HTMLElement>('.jira-related-row')]
    expect(rows.map(row => row.dataset.key)).toEqual(['EPIC-1', 'SUB-1', 'L-1', 'CH-1'])
    expect(rows[2].textContent).toContain('blocks')
    rows[0].click()
    expect(open).toHaveBeenCalledWith(expect.objectContaining({ key: 'EPIC-1', summary: 'about EPIC-1', status: 'Por hacer' }))
  })
})
