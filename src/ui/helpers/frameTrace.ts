import { invoke } from '@tauri-apps/api/core'
import { createFrameWatch, type FrameWatch, type SlowFrame } from '../../core/perf/frameWatch'

// Measures the desktop while it is used: every frame later than SLOW_AFTER_MS
// is written to ~/.bento/frames.log with what was on screen and how much
// terminal output had just been painted. Only while ~/.bento/trace-frames
// exists; otherwise nothing runs.
const SLOW_AFTER_MS = 50
const WRITE_EVERY_MS = 5_000

let watch: FrameWatch | null = null

/** Terminal output handed to xterm to paint, counted while tracing. */
export function noteTerminalOutput(chars: number): void {
  watch?.output(chars)
}

function onScreenPanels(): string[] {
  const names: string[] = []
  for (const tab of document.querySelectorAll<HTMLElement>('.dv-tab.dv-active-tab')) {
    const name = tab.textContent?.trim()
    if (name) names.push(name.slice(0, 40))
  }
  return names
}

export async function startFrameTrace(): Promise<void> {
  const enabled = await invoke<boolean>('frame_trace_enabled').catch(() => false)
  if (!enabled) return
  const pending: string[] = []
  const describe = (frame: SlowFrame): string => JSON.stringify({
    time: new Date().toISOString(),
    gapMs: Math.round(frame.gapMs),
    outputChars: frame.outputChars,
    panels: onScreenPanels(),
    focused: document.hasFocus(),
  })
  watch = createFrameWatch({ slowAfterMs: SLOW_AFTER_MS, onSlow: frame => { pending.push(describe(frame)) } })
  pending.push(JSON.stringify({ time: new Date().toISOString(), started: true }))
  const tick = (now: number): void => {
    watch?.frame(now, document.visibilityState === 'visible')
    requestAnimationFrame(tick)
  }
  requestAnimationFrame(tick)
  setInterval(() => {
    if (!pending.length) return
    const lines = pending.splice(0, pending.length)
    invoke('frame_trace_write', { lines }).catch(() => {})
  }, WRITE_EVERY_MS)
}
