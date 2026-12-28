// Keeps the native webview over its placeholder. Every move and resize of the
// placeholder asks for a sync, but the native view is moved at most once per
// frame and only when its rect really changed: each move is an IPC call plus
// two native operations, and a sash drag asks for one on every event.

export interface Rect {
  rectX: number
  rectY: number
  width: number
  height: number
}

export interface BoundsSyncDeps {
  read: () => Rect
  send: (rect: Rect) => void
  schedule: (frame: () => void) => void
}

export interface BoundsSync {
  request: () => void
  // The native view was placed some other way (created, navigated): the next
  // request must send even if the rect looks the same.
  reset: () => void
}

// Below a pixel the native view lands on the same spot.
const JITTER = 0.5

const near = (a: number, b: number): boolean => Math.abs(a - b) < JITTER

function sameRect(a: Rect, b: Rect): boolean {
  const samePlace = near(a.rectX, b.rectX) && near(a.rectY, b.rectY)
  const sameSize = near(a.width, b.width) && near(a.height, b.height)
  return samePlace && sameSize
}

export function createBoundsSync(deps: BoundsSyncDeps): BoundsSync {
  let pending = false
  let last: Rect | undefined

  const frame = (): void => {
    pending = false
    const rect = deps.read()
    if (last && sameRect(last, rect)) return
    last = rect
    deps.send(rect)
  }

  return {
    request: () => {
      if (pending) return
      pending = true
      deps.schedule(frame)
    },
    reset: () => { last = undefined },
  }
}
