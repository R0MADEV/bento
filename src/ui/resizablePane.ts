import { appT } from '../core/i18n'

// Which side of the container the pane sits on. A right-hand pane is dragged
// from its left edge, so moving the pointer left makes it wider.
export type PaneSide = 'left' | 'right'

export function nextPaneWidth(startWidth: number, dx: number, side: PaneSide, limits: { minWidth: number; maxWidth: number }): number {
  const width = side === 'left' ? startWidth + dx : startWidth - dx
  return Math.min(limits.maxWidth, Math.max(limits.minWidth, width))
}

export interface ResizablePaneOptions {
  target: HTMLElement
  side?: PaneSide
  container: HTMLElement
  initialWidth?: number | null
  minWidth?: number
  minRemaining?: number
  onWidthChange?: (width: number) => void
}

export interface ResizablePaneHandle {
  element: HTMLElement
}

export function createHorizontalResizablePane(options: ResizablePaneOptions): ResizablePaneHandle {
  const { target, container, initialWidth, onWidthChange, side = 'left' } = options
  const minWidth = options.minWidth ?? 180
  const minRemaining = options.minRemaining ?? 280
  if (initialWidth) target.style.width = `${initialWidth}px`

  const element = document.createElement('div')
  element.className = 'resizable-pane-handle'
  element.title = appT('resize')

  element.addEventListener('pointerdown', e => {
    if (e.button !== 0) return
    e.preventDefault()
    const startX = e.clientX
    const startWidth = target.getBoundingClientRect().width
    // Measured once: reading it after each width written forced a layout per move.
    const maxWidth = Math.max(minWidth, container.getBoundingClientRect().width - minRemaining)
    element.setPointerCapture(e.pointerId)
    element.classList.add('dragging')

    const resize = (event: PointerEvent): void => {
      if (!element.hasPointerCapture(event.pointerId)) return
      target.style.width = `${nextPaneWidth(startWidth, event.clientX - startX, side, { minWidth, maxWidth })}px`
    }

    const stop = (event: PointerEvent): void => {
      if (element.hasPointerCapture(event.pointerId)) element.releasePointerCapture(event.pointerId)
      element.classList.remove('dragging')
      onWidthChange?.(target.getBoundingClientRect().width)
      element.removeEventListener('pointermove', resize)
      element.removeEventListener('pointerup', stop)
      element.removeEventListener('pointercancel', stop)
    }

    element.addEventListener('pointermove', resize)
    element.addEventListener('pointerup', stop)
    element.addEventListener('pointercancel', stop)
  })

  return { element }
}
