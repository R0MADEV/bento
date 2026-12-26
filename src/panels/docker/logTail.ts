// A live log on screen keeps only its last lines: a chatty container followed
// for an hour is hundreds of thousands of them, each a string, an entry and a
// node, and each scrolled to on arrival.

export const LIVE_LOG_LINES = 2_000

/// Appends `text` as a line of `pre`, dropping the oldest past `limit`, and
/// keeps the view at the bottom (once per frame, not once per line).
export function appendKept(pre: HTMLElement, text: string, limit: number = LIVE_LOG_LINES): void {
  pre.append(`${text}\n`)
  while (pre.childNodes.length > limit) pre.firstChild?.remove()
  followBottom(pre)
}

const following = new WeakSet<HTMLElement>()

function followBottom(pre: HTMLElement): void {
  if (following.has(pre)) return
  following.add(pre)
  requestAnimationFrame(() => {
    following.delete(pre)
    pre.scrollTop = pre.scrollHeight
  })
}
