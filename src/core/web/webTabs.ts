import { hostOf } from './userAgent'

// The web panel's tabs. A tab may belong to a worktree (`session` is its path):
// it then keeps its own cookies and logins, and opening that worktree again
// goes back to its tab instead of stacking another.

export interface WebTab {
  id: string
  url: string
  title: string
  session?: string
}

export interface WebTabs {
  tabs: WebTab[]
  active: string | null
}

export interface TabRequest {
  url: string
  title?: string
  session?: string
  // Opened without taking the active tab, and without loading its page until
  // it is shown: a stack's other pages cost nothing until looked at.
  background?: boolean
}

export function emptyTabs(): WebTabs {
  return { tabs: [], active: null }
}

function indexOf(state: WebTabs, id: string): number {
  for (let i = 0; i < state.tabs.length; i++) {
    if (state.tabs[i].id === id) return i
  }
  return -1
}

function worktreeTab(state: WebTabs, request: TabRequest): WebTab | undefined {
  if (!request.session) return undefined
  for (const tab of state.tabs) {
    const sameWorktree = tab.session === request.session && tab.url === request.url
    if (sameWorktree) return tab
  }
  return undefined
}

export function openTab(
  state: WebTabs,
  request: TabRequest,
  nextId: () => string,
): { state: WebTabs; tab: WebTab; created: boolean } {
  const existing = worktreeTab(state, request)
  if (existing) {
    const active = request.background ? state.active : existing.id
    return { state: { ...state, active }, tab: existing, created: false }
  }
  // The blank tab a view starts with, alone and never used, takes the first
  // page (or worktree session) asked for instead of staying behind empty.
  const only = state.tabs.length === 1 ? state.tabs[0] : null
  const bringsSomething = request.url !== '' || Boolean(request.session)
  // A worktree browser's blank tab is that worktree's already: its pages
  // take it, another worktree's never do.
  const isPlainBlank = only !== null && only.url === '' && !only.session && bringsSomething
  const isWorktreeBlank = only !== null && only.url === '' && Boolean(only.session) && only.session === request.session && request.url !== ''
  const isUnusedBlank = only !== null && (isPlainBlank || isWorktreeBlank)
  if (isUnusedBlank) {
    const reused: WebTab = { id: only.id, url: request.url, title: request.title ?? '' }
    if (request.session) reused.session = request.session
    return { state: { tabs: [reused], active: reused.id }, tab: reused, created: true }
  }
  const tab: WebTab = { id: nextId(), url: request.url, title: request.title ?? '' }
  if (request.session) tab.session = request.session
  const keepsActive = request.background && state.active !== null
  const active = keepsActive ? state.active : tab.id
  return { state: { tabs: [...state.tabs, tab], active }, tab, created: true }
}

// Whether any tab has a page: a browser with only its blank tab has none,
// and its pages are looked for again when it is shown.
export function hasPages(state: WebTabs): boolean {
  return state.tabs.some(tab => tab.url !== '')
}

export function activateTab(state: WebTabs, id: string): WebTabs {
  if (indexOf(state, id) < 0) return state
  return { ...state, active: id }
}

// The tab on the right takes over, else the one on the left.
export function closeTab(state: WebTabs, id: string): WebTabs {
  const at = indexOf(state, id)
  if (at < 0) return state
  const tabs = [...state.tabs.slice(0, at), ...state.tabs.slice(at + 1)]
  if (state.active !== id) return { tabs, active: state.active }
  const neighbour = tabs[at] ?? tabs[at - 1]
  return { tabs, active: neighbour?.id ?? null }
}

export function followTab(state: WebTabs, id: string, url: string): WebTabs {
  const at = indexOf(state, id)
  if (at < 0) return state
  const tabs = [...state.tabs]
  tabs[at] = { ...tabs[at], url }
  return { ...state, tabs }
}

export function tabLabel(tab: WebTab, blank: string): string {
  if (tab.title) return tab.title
  if (!tab.url) return blank
  return hostOf(tab.url) || tab.url
}

// A page asked for a new window (a link with a target, window.open): it opens
// as a tab of the same panel. A worktree tab's page stays in that worktree's
// session and name; any other opens as a plain tab named by its host.
export function openedFrom(opener: WebTab, url: string): TabRequest {
  if (!opener.session) return { url }
  return { url, title: opener.title, session: opener.session }
}

// The page the active tab still has to load: a background tab gets its page
// the first time it is shown (or after it was put to sleep).
export function pendingLoad(state: WebTabs, loaded: ReadonlySet<string>): string | undefined {
  for (const tab of state.tabs) {
    if (tab.id !== state.active) continue
    if (!tab.url || loaded.has(tab.id)) return undefined
    return tab.url
  }
  return undefined
}
