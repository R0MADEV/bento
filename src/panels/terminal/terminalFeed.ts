import { invoke } from '@tauri-apps/api/core'
import { DETACH_AFTER_MS, feedAction, hiddenSignal } from '../../core/terminal/hiddenFeed'
import { followActivity, type Activity } from '../../core/terminal/terminalActivity'

// Follows a terminal's output only while it is on screen, or was moments ago
// (`core/terminal/hiddenFeed` decides). Off screen for a while, it unsubscribes:
// the daemon keeps it running. Back on screen, the panel is cleared and the
// daemon replays its scrollback (`pty_follow`).

export interface TerminalFeedHooks {
  // The terminal exists in the daemon and this panel already follows it.
  ready: Promise<unknown>
  // New output while unfollowed: the "something new" dot.
  onHiddenOutput: () => void
  // A command finished while unfollowed.
  onHiddenDone: () => void
}

export interface TerminalFeed {
  // Whether this panel follows the output now: one that let go of it has
  // nothing to detach when it closes.
  following: () => boolean
  dispose: () => void
}

export function attachTerminalFeed(id: string, root: HTMLElement, hooks: TerminalFeedHooks): TerminalFeed {
  let ready = false
  let disposed = false
  // Whether it is on screen, once the first look told (`known`).
  let known = false
  let visible = false
  let seen = false
  let following = true
  let hiddenSince: number | null = null
  let lastActivity: Activity | null = null
  let timer: ReturnType<typeof setTimeout> | undefined

  const apply = (): void => {
    if (!ready || disposed || !known) return
    const action = feedAction({ visible, following, hiddenSince, now: Date.now(), seen })
    if (action === 'unfollow') {
      following = false
      invoke('pty_detach', { id }).catch(() => {})
      return
    }
    if (action === 'follow') {
      following = true
      // The app clears the panel (`pty-reset`) before the daemon's replay.
      invoke('pty_follow', { id }).catch(() => {})
    }
  }

  // On screen: inside the viewport and not under `visibility: hidden`, which
  // is how the agents hub stacks its inactive terminals (keeping their size)
  // and which the intersection observer alone does not see.
  let intersecting = false
  const decide = (): void => {
    const shown = intersecting && getComputedStyle(root).visibility === 'visible'
    const isSame = known && shown === visible
    if (isSame) return
    known = true
    visible = shown
    if (visible) seen = true
    if (timer) clearTimeout(timer)
    timer = undefined
    hiddenSince = visible ? null : Date.now()
    if (!visible) timer = setTimeout(apply, DETACH_AFTER_MS)
    apply()
  }

  // An ancestor changing its class or style may hide or show it: watched on
  // each of them, followed again whenever the panel moves. Not <html>, whose
  // class the status-dot pulse flips every second (ui/helpers/pulseClock).
  const ancestors = new MutationObserver(decide)
  const watchAncestors = (): void => {
    ancestors.disconnect()
    for (let node = root.parentElement; node && node !== document.documentElement; node = node.parentElement) {
      ancestors.observe(node, { attributes: true, attributeFilter: ['class', 'style', 'hidden'] })
    }
  }

  const observer = new IntersectionObserver(entries => {
    intersecting = entries[0]?.isIntersecting ?? false
    watchAncestors()
    decide()
  }, { threshold: 0 })
  observer.observe(root)

  const stopActivity = followActivity(id, state => {
    const signal = hiddenSignal(lastActivity, state.activity)
    lastActivity = state.activity
    if (following) return
    if (signal === 'output') hooks.onHiddenOutput()
    if (signal === 'done') hooks.onHiddenDone()
  })

  void hooks.ready.then(() => { ready = true; apply() })

  return {
    following: () => following,
    dispose: () => {
      disposed = true
      if (timer) clearTimeout(timer)
      observer.disconnect()
      ancestors.disconnect()
      stopActivity()
    },
  }
}
