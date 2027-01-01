// One panel asking another for something: open a page in the web panel, a
// task's branch in Tech Review. The workspace shows the panel on `event`;
// the panel may not exist yet (created, or loaded lazily, on show), so a
// request waits here until a panel listens.

export interface PanelRequests<T> {
  request: (value: T) => void
  /** Listens for requests; the function it gives back stops listening. */
  on: (listener: (value: T) => void) => () => void
}

export function createPanelRequests<T>(event: string): PanelRequests<T> {
  const pending: T[] = []
  const listeners: ((value: T) => void)[] = []

  const request = (value: T): void => {
    const panel = listeners[0]
    if (panel) panel(value)
    if (!panel) pending.push(value)
    window.dispatchEvent(new CustomEvent(event))
  }

  const on = (listener: (value: T) => void): (() => void) => {
    listeners.push(listener)
    for (const value of pending.splice(0)) listener(value)
    return () => {
      const at = listeners.indexOf(listener)
      if (at >= 0) listeners.splice(at, 1)
    }
  }

  return { request, on }
}
