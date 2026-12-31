import type { Activity } from './terminalActivity'

// A terminal off screen (an agent in a hidden hub, a tab behind another) does
// not need its output here: xterm parses every byte on the interface's thread,
// so twenty busy hidden terminals froze the app for over a second. Once hidden
// for a while it stops following its output; the daemon keeps running it and
// keeps its scrollback, which it replays when the terminal is followed again.
// Short absences (switching tabs) keep following, so nothing is repainted.
export const DETACH_AFTER_MS = 15_000

export interface FeedState {
  visible: boolean
  following: boolean
  // When it went off screen; null while on screen or not yet known.
  hiddenSince: number | null
  now: number
  // Whether it was ever on screen. One never shown (adopted from the phone or
  // the CLI into a hidden hub) has nothing painted to keep: it goes at once.
  seen: boolean
}

export type FeedAction = 'follow' | 'unfollow' | 'none'

export function feedAction(state: FeedState): FeedAction {
  if (state.visible) return state.following ? 'none' : 'follow'
  if (!state.following) return 'none'
  if (!state.seen) return 'unfollow'
  if (state.hiddenSince === null) return 'none'
  const isHiddenLongEnough = state.now - state.hiddenSince >= DETACH_AFTER_MS
  return isHiddenLongEnough ? 'unfollow' : 'none'
}

// While not followed, what its output used to tell (the "something new" dot,
// the "command finished" toast) comes from the daemon's activity instead.
export type HiddenSignal = 'output' | 'done' | 'none'

export function hiddenSignal(before: Activity | null, now: Activity): HiddenSignal {
  if (before === null || before === now) return 'none'
  if (now === 'working') return 'output'
  if (before === 'working' && now === 'idle') return 'done'
  return 'none'
}

export interface Look {
  // In the page at all: a panel taken out of it (a tab behind another, a hub
  // never shown) is not on screen, whatever the observer said last.
  connected: boolean
  intersecting: boolean
  visibility: string
}

export function isOnScreen(look: Look): boolean {
  return look.connected && look.intersecting && look.visibility === 'visible'
}

export interface Box {
  top: number
  left: number
  bottom: number
  right: number
  width: number
  height: number
}

// Whether a box laid out in the page meets the viewport: what the observer
// would say, measured when it has not said it yet.
export function intersectsViewport(box: Box, viewport: { width: number; height: number }): boolean {
  if (box.width <= 0 || box.height <= 0) return false
  if (box.bottom <= 0 || box.right <= 0) return false
  return box.top < viewport.height && box.left < viewport.width
}
