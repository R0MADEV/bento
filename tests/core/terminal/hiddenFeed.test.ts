import { describe, expect, it } from 'vitest'
import { DETACH_AFTER_MS, feedAction, hiddenSignal, isOnScreen, intersectsViewport } from '../../../src/core/terminal/hiddenFeed'

describe('feed of a terminal off screen', () => {
  it('keeps following a terminal on screen', () => {
    expect(feedAction({ visible: true, following: true, hiddenSince: null, now: 0, seen: true })).toBe('none')
  })

  it('follows again a terminal that comes back on screen', () => {
    expect(feedAction({ visible: true, following: false, hiddenSince: null, now: 0, seen: true })).toBe('follow')
  })

  it('keeps following a terminal hidden only for a moment, as a tab switch', () => {
    expect(feedAction({ visible: false, following: true, hiddenSince: 1_000, now: 1_000 + DETACH_AFTER_MS - 1, seen: true })).toBe('none')
  })

  it('stops following a terminal hidden for a while', () => {
    expect(feedAction({ visible: false, following: true, hiddenSince: 1_000, now: 1_000 + DETACH_AFTER_MS, seen: true })).toBe('unfollow')
  })

  it('does nothing more for a terminal already not followed', () => {
    expect(feedAction({ visible: false, following: false, hiddenSince: 0, now: DETACH_AFTER_MS * 10, seen: true })).toBe('none')
  })

  it('stops following at once a terminal never on screen, as one adopted from the phone', () => {
    expect(feedAction({ visible: false, following: true, hiddenSince: 5_000, now: 5_000, seen: false })).toBe('unfollow')
  })

  it('waits while it is not known since when it is hidden', () => {
    expect(feedAction({ visible: false, following: true, hiddenSince: null, now: DETACH_AFTER_MS * 10, seen: true })).toBe('none')
  })
})

describe('what an unfollowed terminal still tells, from the daemon', () => {
  it('marks new output once it starts working', () => {
    expect(hiddenSignal('idle', 'working')).toBe('output')
  })

  it('tells a command finished once it stops working', () => {
    expect(hiddenSignal('working', 'idle')).toBe('done')
  })

  it('says nothing when it keeps its state', () => {
    expect(hiddenSignal('working', 'working')).toBe('none')
    expect(hiddenSignal('idle', 'idle')).toBe('none')
  })

  it('says nothing of the first state heard, which is no change', () => {
    expect(hiddenSignal(null, 'working')).toBe('none')
  })

  it('leaves a terminal waiting on the user to its attention dot', () => {
    expect(hiddenSignal('working', 'waiting')).toBe('none')
  })
})

// A terminal adopted into a hub that is not in the page (an agent opened
// from the phone) was followed forever: the intersection observer never told
// about it, so its output kept reaching the desktop. Out of the page, it is
// not on screen, whatever the observer said last.
describe('isOnScreen', () => {
  const look = { connected: true, intersecting: true, visibility: 'visible' }

  it('is on screen only in the page, in the viewport and not hidden', () => {
    expect(isOnScreen(look)).toBe(true)
    expect(isOnScreen({ ...look, connected: false })).toBe(false)
    expect(isOnScreen({ ...look, intersecting: false })).toBe(false)
    expect(isOnScreen({ ...look, visibility: 'hidden' })).toBe(false)
  })
})

describe('intersectsViewport', () => {
  const viewport = { width: 1000, height: 800 }

  it('measures it when the observer has not told yet', () => {
    expect(intersectsViewport({ top: 10, left: 10, bottom: 200, right: 300, width: 290, height: 190 }, viewport)).toBe(true)
    expect(intersectsViewport({ top: 0, left: 0, bottom: 0, right: 0, width: 0, height: 0 }, viewport)).toBe(false)
    expect(intersectsViewport({ top: 900, left: 10, bottom: 1000, right: 300, width: 290, height: 100 }, viewport)).toBe(false)
  })
})
