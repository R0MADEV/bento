// A web page is a native view, painted above Bento's HTML: a menu or popover
// opened over it showed behind it. Whatever covers it says so while open, and
// the pages on screen step aside (WebPanel, embeddedWeb) until the last one
// that covers them closes.

/** Told on the window: true while something covers the pages, false after. */
export const WEB_OVERLAY = 'bento:web-overlay'

let covering = 0

function tell(covered: boolean): void {
  window.dispatchEvent(new CustomEvent<boolean>(WEB_OVERLAY, { detail: covered }))
}

/** Something opens over the pages; returns how to say it closed (once). */
export function coverWeb(): () => void {
  covering += 1
  if (covering === 1) tell(true)
  let closed = false
  return () => {
    if (closed) return
    closed = true
    covering -= 1
    if (covering === 0) tell(false)
  }
}
