import type { TabRequest } from './webTabs'

// Any panel (a task's stack, a link) can ask to open a page in Bento's web
// panel. The workspace shows the panel on OPEN_WEB_EVENT; the panel may not
// exist yet (created, or loaded lazily, on show), so the request waits here
// until a panel listens.
export const OPEN_WEB_EVENT = 'bento:open-web'

type Listener = (request: TabRequest) => void

const pending: TabRequest[] = []
const listeners: Listener[] = []

export function requestWebTab(request: TabRequest): void {
  const panel = listeners[0]
  if (panel) panel(request)
  if (!panel) pending.push(request)
  window.dispatchEvent(new CustomEvent(OPEN_WEB_EVENT))
}

export function onWebTabRequest(listener: Listener): () => void {
  listeners.push(listener)
  for (const request of pending.splice(0)) listener(request)
  return () => {
    const at = listeners.indexOf(listener)
    if (at >= 0) listeners.splice(at, 1)
  }
}
