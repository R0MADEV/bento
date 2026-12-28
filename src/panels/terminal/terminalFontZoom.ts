import { zoomOf } from '../../ui/helpers/zoom'

// A terminal in a zoomed region is not scaled with the rest (styles.css
// undoes the zoom on `.xterm`): it shows the size the user chose times the
// region's zoom, so its text grows while xterm still fits rows to its box.

const MIN_CHOSEN = 8
const MAX_CHOSEN = 32
const MIN_SHOWN = 6
const MAX_SHOWN = 64

const clamp = (value: number, min: number, max: number): number => Math.max(min, Math.min(max, value))

export interface TerminalFont {
  /** The size picked with Cmd+wheel or a profile, before the region zoom. */
  chosen: () => number
  choose: (size: number) => void
  /** The size xterm draws at, read from the region zoom each time. */
  shown: () => number
}

export function createTerminalFont(root: HTMLElement, initial: number): TerminalFont {
  let chosen = clamp(initial, MIN_CHOSEN, MAX_CHOSEN)
  return {
    chosen: () => chosen,
    choose: size => { chosen = clamp(size, MIN_CHOSEN, MAX_CHOSEN) },
    shown: () => clamp(Math.round(chosen * zoomOf(root)), MIN_SHOWN, MAX_SHOWN),
  }
}
