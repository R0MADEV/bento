// Notes the frames the window took too long to draw, and how much terminal
// output was painted just before each: what makes the desktop stutter is
// measured instead of guessed.

export interface SlowFrame {
  /** When the late frame came, in the clock `frame` is given. */
  at: number
  /** Time since the frame before it. */
  gapMs: number
  /** Terminal output painted between the two frames. */
  outputChars: number
}

export interface FrameWatch {
  /** A frame was drawn at `now`; `onScreen` is false while the window can't be seen. */
  frame(now: number, onScreen: boolean): void
  /** `chars` of terminal output were handed to a terminal to paint. */
  output(chars: number): void
}

// A window behind others is drawn seldom or not at all, which is the system
// resting rather than a stutter: gaps this long are not counted.
const RESTING_GAP_MS = 2_000

export function createFrameWatch(options: { slowAfterMs: number; onSlow: (frame: SlowFrame) => void }): FrameWatch {
  let last: number | null = null
  let outputChars = 0
  return {
    frame(now, onScreen) {
      const previous = last
      last = onScreen ? now : null
      const painted = outputChars
      outputChars = 0
      if (previous === null) return
      const gapMs = now - previous
      const isStutter = gapMs > options.slowAfterMs && gapMs < RESTING_GAP_MS
      if (isStutter) options.onSlow({ at: now, gapMs, outputChars: painted })
    },
    output(chars) {
      outputChars += chars
    },
  }
}
