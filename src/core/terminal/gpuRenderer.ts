// Whether a terminal paints with WebGL or with xterm's DOM renderer. The DOM
// renderer recomputes styles and repaints text on the CPU for every update,
// which a live agent makes several times a second; WebGL draws the same on
// the GPU for a fraction of it. But every WebGL terminal keeps its own glyph
// atlas in GPU memory (shared with RAM on Apple Silicon), so only one holds
// it: the terminal last worked in, while it is on screen. The others, and one
// whose context was lost, stay on the DOM.
export const MAX_GPU_TERMINALS = 1

export interface GpuState {
  visible: boolean
  // The user's choice: off brings every terminal back to the DOM.
  allowed: boolean
  lost: boolean
  attached: boolean
  // This is the terminal last worked in.
  owner: boolean
}

export type GpuAction = 'attach' | 'detach' | 'none'

export function gpuAction(state: GpuState): GpuAction {
  const wanted = state.owner && state.visible && state.allowed && !state.lost
  if (state.attached) return wanted ? 'none' : 'detach'
  return wanted ? 'attach' : 'none'
}
