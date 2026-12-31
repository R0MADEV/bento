import { describe, expect, it } from 'vitest'
import { outOfSight, sightChanges } from '../../../src/core/web/outOfSight'

describe('a web tab out of sight', () => {
  it('is in sight only while it is the active tab of a panel on screen in the focused window', () => {
    expect(outOfSight({ panelShown: true, active: true, windowFocused: true })).toBe(false)
  })

  it('is out of sight behind another tab, in a hidden panel or while Bento is away', () => {
    expect(outOfSight({ panelShown: true, active: false, windowFocused: true })).toBe(true)
    expect(outOfSight({ panelShown: false, active: true, windowFocused: true })).toBe(true)
    expect(outOfSight({ panelShown: true, active: true, windowFocused: false })).toBe(true)
  })
})

describe('what each tab is told', () => {
  it('tells only the tabs whose sight changed', () => {
    const before = new Map([['a', false], ['b', true]])
    const now = new Map([['a', true], ['b', true], ['c', false]])
    expect(sightChanges(before, now)).toEqual([{ id: 'a', hidden: true }, { id: 'c', hidden: false }])
  })

  it('tells nothing when nothing changed', () => {
    const same = new Map([['a', false]])
    expect(sightChanges(same, new Map(same))).toEqual([])
  })
})
