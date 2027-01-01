export interface Point { x: number; y: number }
export interface Size { width: number; height: number }

// Margins by which it may peek out past each edge. Letting it stick out a bit
// is handy; letting it get lost entirely makes it impossible to get back.
const EDGE = 16
const BOTTOM_EDGE = 32

/// Keeps a floating window inside the screen after dragging it or after
/// a size or zoom change.
export function clampToViewport(position: Point, size: Size, viewport: Size): Point {
  const minX = -EDGE
  const maxX = Math.max(minX, viewport.width - size.width - EDGE)
  const minY = Math.min(EDGE, size.height + BOTTOM_EDGE - viewport.height)
  const maxY = Math.max(minY, viewport.height - size.height - BOTTOM_EDGE)
  return {
    x: Math.max(minX, Math.min(maxX, position.x)),
    y: Math.max(minY, Math.min(maxY, position.y)),
  }
}

// Where the widget starts, in from the left edge; x is measured from there.
const ORIGIN = 16

/// Sends a floating button to the side of the screen it was dropped nearer,
/// so it rests on an edge instead of over a panel's buttons.
export function snapToSide(position: Point, size: Size, viewport: Size): Point {
  const center = ORIGIN + position.x + size.width / 2
  if (center < viewport.width / 2) return { x: 0, y: position.y }
  return { x: viewport.width - size.width - 2 * ORIGIN, y: position.y }
}
