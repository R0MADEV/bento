import type { Terminal } from 'xterm'
import { WebglAddon } from 'xterm-addon-webgl'
import { gpuAction } from '../../core/terminal/gpuRenderer'

// Paints the terminal last worked in with WebGL while it is on screen, every
// other one with the DOM renderer (`core/terminal/gpuRenderer` decides). Off
// unless `bento.terminal.gpu` is `on` in localStorage: measured on macOS, the
// first WebGL context costs ~400 MB of GPU memory and ~170 MB more in the page
// for 5–8 points less CPU, a bad trade when memory matters more.
const GPU_PREF = 'bento.terminal.gpu'

const gpuAllowed = (): boolean => localStorage.getItem(GPU_PREF) === 'on'

// Every terminal of the window re-decides when the owner changes.
const terminals = new Set<() => void>()
let owner: object | null = null

export interface TerminalGpu {
  dispose: () => void
}

export function attachTerminalGpu(term: Terminal, root: HTMLElement): TerminalGpu {
  const self = {}
  let addon: WebglAddon | undefined
  let visible = false
  let lost = false

  const detach = (): void => {
    if (!addon) return
    const held = addon
    addon = undefined
    // Its dispose may throw; a terminal must never break over its renderer.
    try { held.dispose() } catch { /* back on the DOM either way */ }
  }

  const attach = (): void => {
    try {
      const created = new WebglAddon()
      created.onContextLoss(() => { lost = true; detach() })
      term.loadAddon(created)
      addon = created
    } catch {
      // No WebGL here (a GPU-less machine): the DOM renderer stays.
      lost = true
    }
  }

  const apply = (): void => {
    const action = gpuAction({ visible, allowed: gpuAllowed(), lost, attached: addon !== undefined, owner: owner === self })
    if (action === 'attach') attach()
    if (action === 'detach') detach()
  }
  terminals.add(apply)

  // Working in a terminal makes it the owner; the previous one gives its
  // context back first.
  const claim = (): void => {
    if (owner === self) return
    owner = self
    for (const decide of terminals) {
      if (decide !== apply) decide()
    }
    apply()
  }
  root.addEventListener('focusin', claim)

  const observer = new IntersectionObserver(entries => {
    visible = entries[0]?.isIntersecting ?? false
    apply()
  }, { threshold: 0 })
  observer.observe(root)

  return {
    dispose: () => {
      observer.disconnect()
      root.removeEventListener('focusin', claim)
      terminals.delete(apply)
      if (owner === self) owner = null
      detach()
    },
  }
}
