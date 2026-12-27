import { splitAtSyncBoundary } from './syncOutput'

// Holds an open synchronized frame (DEC 2026) until it closes, so xterm never
// paints a half-erased one, but never for longer than the cap: counted from
// when the frame opened, not from the last chunk, or a program that keeps
// streaming inside an open frame would show nothing until it stopped.
const OPEN_FRAME_CAP_MS = 150

export interface FrameBuffer {
  feed(text: string): void
  stop(): void
}

export function createFrameBuffer(paint: (text: string) => void): FrameBuffer {
  let pending = ''
  let cap: ReturnType<typeof setTimeout> | undefined
  const release = (): void => {
    cap = undefined
    if (!pending) return
    const held = pending
    pending = ''
    paint(held)
  }
  return {
    feed(text) {
      const { flush, keep } = splitAtSyncBoundary(pending + text)
      pending = keep
      if (flush) paint(flush)
      if (!pending && cap) { clearTimeout(cap); cap = undefined }
      if (pending && !cap) cap = setTimeout(release, OPEN_FRAME_CAP_MS)
    },
    stop() {
      if (cap) clearTimeout(cap)
      cap = undefined
      pending = ''
    },
  }
}
