// A stream of text shown in one element: chunks are kept in memory and
// painted at most once a frame, only the last `cap` characters, and the view
// follows the end only while the reader was already there. Reading the text
// back from the DOM, rewriting it and forcing a layout per chunk made a fast
// stream stutter, and scrolling on every chunk pulled the reader back down.
const AT_BOTTOM_PX = 24

export function isAtBottom(element: HTMLElement): boolean {
  return element.scrollHeight - element.scrollTop - element.clientHeight <= AT_BOTTOM_PX
}

export function createTailPainter(
  element: HTMLElement,
  cap: number,
  schedule: (paint: () => void) => void = paint => { requestAnimationFrame(paint) },
): (chunk: string) => void {
  let text = ''
  let queued = false
  let follow = false
  const paint = (): void => {
    queued = false
    element.textContent = text
    if (follow) element.scrollTop = element.scrollHeight
  }
  return chunk => {
    text = (text + chunk).slice(-cap)
    if (queued) return
    queued = true
    follow = isAtBottom(element)
    schedule(paint)
  }
}
