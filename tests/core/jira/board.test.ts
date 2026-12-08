import { describe, it, expect } from 'vitest'
import { statusCategoryClass } from '../../../src/core/jira/board'

describe('statusCategoryClass', () => {
  it('maps done', () => {
    expect(statusCategoryClass('done')).toBe('jira-st-done')
  })

  it('maps in-progress (indeterminate)', () => {
    expect(statusCategoryClass('indeterminate')).toBe('jira-st-progress')
  })

  it('maps to-do (new) and anything else', () => {
    expect(statusCategoryClass('new')).toBe('jira-st-todo')
    expect(statusCategoryClass('')).toBe('jira-st-todo')
  })
})
