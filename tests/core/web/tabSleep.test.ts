import { describe, it, expect } from 'vitest'
import { tabsToSleep } from '../../../src/core/web/tabSleep'

const MIN = 60_000
const tab = (id: string) => ({ id, url: `https://${id}.com/`, title: '' })

describe('tabsToSleep', () => {
  const tabs = ['a', 'b', 'c', 'd'].map(tab)
  const now = 100 * MIN

  it('puts to sleep the tabs unused for a while, keeping the two last used warm', () => {
    const lastShown = { a: now, b: now - 20 * MIN, c: now - 30 * MIN, d: now - 40 * MIN }
    const asleep = tabsToSleep({ tabs, active: 'a', lastShown, loaded: new Set(['a', 'b', 'c', 'd']), now })
    expect(asleep).toEqual(['d'])
  })

  it('never puts the active tab to sleep', () => {
    const lastShown = { a: now - 60 * MIN, b: now, c: now, d: now }
    const asleep = tabsToSleep({ tabs, active: 'a', lastShown, loaded: new Set(['a']), now })
    expect(asleep).toEqual([])
  })

  it('keeps a tab used recently even past the warm ones', () => {
    const lastShown = { a: now, b: now - MIN, c: now - 2 * MIN, d: now - 3 * MIN }
    const asleep = tabsToSleep({ tabs, active: 'a', lastShown, loaded: new Set(['a', 'b', 'c', 'd']), now })
    expect(asleep).toEqual([])
  })

  it('ignores tabs whose page is not loaded: they already cost nothing', () => {
    const lastShown = { a: now, b: now - 50 * MIN, c: now - 50 * MIN, d: now - 50 * MIN }
    const asleep = tabsToSleep({ tabs, active: 'a', lastShown, loaded: new Set(['a', 'd']), now })
    expect(asleep).toEqual([])
  })

  it('a tab never shown counts as unused since forever', () => {
    const asleep = tabsToSleep({ tabs, active: 'a', lastShown: { a: now }, loaded: new Set(['a', 'b', 'c', 'd']), now })
    expect(asleep).toEqual(['d'])
  })
})
