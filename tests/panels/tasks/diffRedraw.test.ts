import { describe, expect, it } from 'vitest'
import { shouldRedraw } from '../../../src/panels/tasks/diffRedraw'

// A diff refreshed every few seconds replaced the commit box with it: in the
// rebase's edit step the message being written went back to the original.
describe('redrawing a refreshed diff', () => {
  const untouched = { value: 'fix: subject', initial: 'fix: subject', isFocused: false }

  it('happens only when the diff changed', () => {
    expect(shouldRedraw('diff a', 'diff a', untouched)).toBe(false)
    expect(shouldRedraw('diff a', 'diff b', untouched)).toBe(true)
    expect(shouldRedraw('diff a', null, untouched)).toBe(false)
  })

  it('never happens under a commit message being written', () => {
    expect(shouldRedraw('diff a', 'diff b', { ...untouched, value: 'fix: better subject' })).toBe(false)
    expect(shouldRedraw('diff a', 'diff b', { ...untouched, isFocused: true })).toBe(false)
  })

  it('happens with no commit box on screen', () => {
    expect(shouldRedraw('diff a', 'diff b', null)).toBe(true)
  })
})
