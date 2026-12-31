import { everyWhileVisible } from './everyWhileVisible'

// The status dots (an agent working, a bell) blink to draw the eye. An
// infinite CSS animation, even on the GPU, keeps the compositor drawing 60
// frames a second for as long as one dot is on screen; this clock flips one
// class on the document once a beat instead, and stops while Bento is not
// visible. The dots' dim look is in styles.css (`html.bento-pulse-dim`).
export const PULSE_CLASS = 'bento-pulse-dim'
export const PULSE_EVERY_MS = 900

export function startPulseClock(): () => void {
  const root = document.documentElement
  const stopBeating = everyWhileVisible(() => { root.classList.toggle(PULSE_CLASS) }, PULSE_EVERY_MS)
  return () => {
    stopBeating()
    root.classList.remove(PULSE_CLASS)
  }
}
