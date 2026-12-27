// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { createHorizontalResizablePane } from '../../src/ui/resizablePane'

function pointer(type: string, clientX: number): PointerEvent {
  return Object.assign(new Event(type), { button: 0, clientX, pointerId: 1, preventDefault() {} }) as unknown as PointerEvent
}

// Measuring the container on every pointer move, right after writing the
// pane's width, forced a layout per move: dragging a splitter next to
// terminals stuttered.
describe('dragging a pane splitter', () => {
  it('measures the container once per drag, not on every move', () => {
    const container = document.createElement('div')
    const target = document.createElement('div')
    const measure = vi.fn(() => ({ width: 1_000 }) as DOMRect)
    container.getBoundingClientRect = measure
    target.getBoundingClientRect = () => ({ width: 300 }) as DOMRect
    const { element } = createHorizontalResizablePane({ target, container })
    element.setPointerCapture = () => {}
    element.hasPointerCapture = () => true
    element.releasePointerCapture = () => {}

    element.dispatchEvent(pointer('pointerdown', 0))
    for (let x = 1; x <= 20; x += 1) element.dispatchEvent(pointer('pointermove', x * 5))

    expect(measure).toHaveBeenCalledTimes(1)
    expect(target.style.width).toBe('400px')
  })
})
