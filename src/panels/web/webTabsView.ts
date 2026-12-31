import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { t as i18nT } from '../../i18n'
import { createBoundsSync, type Rect } from '../../core/web/boundsSync'
import { tabsToSleep } from '../../core/web/tabSleep'
import { followedUrl } from '../../core/web/followedUrl'
import {
  activateTab, closeTab, emptyTabs, followTab, hasPages, openedFrom, openTab, pendingLoad, tabLabel,
  type TabRequest, type WebTab, type WebTabs,
} from '../../core/web/webTabs'
import { outOfSight, sightChanges } from '../../core/web/outOfSight'
import { icon } from '../../ui/helpers/icons'
import { getCurrentWindow } from '@tauri-apps/api/window'

// The web panel's tabs: the strip above the bar and one native webview per
// tab. Only the active tab's webview is shown; the others stay alive behind
// it (hidden natively, so WebKit throttles them) and keep their page.

export interface WebTabsDeps {
  panelId: string
  getRect: () => Rect
  // The active tab changed, or the page it shows did.
  onActive: (tab: WebTab) => void
  // A tab reached a page from inside the web (a link, a redirect).
  onFollowed: (tab: WebTab) => void
  // A tab opened on a page: the panel loads it (history, engine) in the active tab.
  load: (url: string) => void
  // A worktree's browser: every blank tab is that worktree's (its session),
  // so a page typed in one never uses another's data.
  session?: string
}

export interface WebTabsView {
  strip: HTMLElement
  active: () => WebTab
  open: (request: TabRequest) => void
  navigate: (url: string, userAgent: string | null) => void
  reload: () => void
  // Opens WebKit's inspector on the active tab's page.
  inspect: () => void
  // Whether the panel is on screen; the active tab's webview follows it.
  setShown: (shown: boolean) => void
  // Whether the panel is on screen, menus over it aside: a page out of sight
  // (in a call) opens its floating window.
  setOnScreen: (onScreen: boolean) => void
  requestBounds: () => void
  // Whether any tab has a page (`core/web/webTabs.hasPages`).
  hasPages: () => boolean
  dispose: () => void
}

interface Loaded { id: string; url: string }
const SLEEP_CHECK_MS = 60_000
interface OpenedWindow { opener: string; url: string }

export function createWebTabsView(deps: WebTabsDeps): WebTabsView {
  let counter = 0
  const nextId = (): string => `t${++counter}`
  const nativeId = (tab: WebTab): string => `${deps.panelId}-${tab.id}`

  const blank = (): TabRequest => (deps.session ? { url: '', session: deps.session } : { url: '' })
  let state: WebTabs = openTab(emptyTabs(), blank(), nextId).state
  let panelShown = true
  // The native webview on screen now, if any.
  let shownNative: string | null = null
  // Tabs whose webview exists (it is created on the tab's first page).
  const created = new Set<string>()
  // When each tab was last shown, to put the unused ones to sleep.
  const lastShown: Record<string, number> = {}

  const strip = document.createElement('div')
  strip.className = 'web-tabs'

  const active = (): WebTab => {
    for (const tab of state.tabs) {
      if (tab.id === state.active) return tab
    }
    return state.tabs[0]
  }

  const bounds = createBoundsSync({
    read: deps.getRect,
    send: rect => {
      if (!shownNative) return
      invoke('web_panel_set_bounds', { id: shownNative, ...rect }).catch(() => {})
    },
    schedule: frame => { requestAnimationFrame(frame) },
  })

  const setNativeVisible = (id: string, visible: boolean): void => {
    invoke('web_panel_set_visible', { id, visible }).catch(() => {})
  }

  // Each page is told when it goes out of sight and comes back
  // (core/web/outOfSight): one in a call opens its floating window.
  let onScreen = true
  let windowFocused = true
  const told = new Map<string, boolean>()
  const tellSight = (): void => {
    const now = new Map<string, boolean>()
    for (const tab of state.tabs) {
      if (!created.has(tab.id)) continue
      now.set(tab.id, outOfSight({ panelShown: onScreen, active: tab.id === state.active, windowFocused }))
    }
    for (const change of sightChanges(told, now)) {
      told.set(change.id, change.hidden)
      const tab = state.tabs.find(candidate => candidate.id === change.id)
      if (tab) invoke('web_panel_set_hidden', { id: nativeId(tab), hidden: change.hidden }).catch(() => {})
    }
    for (const id of told.keys()) {
      if (!now.has(id)) told.delete(id)
    }
  }
  const unlistenFocus = getCurrentWindow().onFocusChanged(({ payload }) => {
    windowFocused = payload
    tellSight()
  })

  // Show the active tab's webview when the panel is on screen, hide the rest.
  const apply = (): void => {
    tellSight()
    const tab = active()
    const hasPage = created.has(tab.id)
    const wanted = panelShown && hasPage ? nativeId(tab) : null
    if (wanted === shownNative) return
    if (shownNative) setNativeVisible(shownNative, false)
    shownNative = wanted
    if (!wanted) return
    setNativeVisible(wanted, true)
    bounds.reset()
    bounds.request()
  }

  const render = (): void => {
    strip.replaceChildren()
    for (const tab of state.tabs) strip.appendChild(tabButton(tab))
    const add = document.createElement('button')
    add.className = 'web-tab-add'
    add.title = i18nT('web.newTab')
    add.innerHTML = icon('plus')
    add.addEventListener('click', () => open(blank()))
    strip.appendChild(add)
  }

  const tabButton = (tab: WebTab): HTMLElement => {
    const button = document.createElement('div')
    button.className = 'web-tab'
    button.classList.toggle('active', tab.id === state.active)
    button.title = tab.url || i18nT('web.newTab')
    if (tab.session) button.insertAdjacentHTML('beforeend', icon('git-branch'))
    const label = Object.assign(document.createElement('span'), {
      className: 'web-tab-label',
      textContent: tabLabel(tab, i18nT('web.newTab')),
    })
    const close = document.createElement('button')
    close.className = 'web-tab-close'
    close.title = i18nT('web.closeTab')
    close.innerHTML = icon('x')
    close.addEventListener('click', e => { e.stopPropagation(); closeOne(tab) })
    button.append(label, close)
    button.addEventListener('click', () => select(tab.id))
    button.addEventListener('auxclick', e => { if (e.button === 1) closeOne(tab) })
    return button
  }

  const changed = (): void => {
    if (state.active) lastShown[state.active] = Date.now()
    render()
    apply()
    deps.onActive(active())
  }

  const select = (id: string): void => {
    if (id === state.active) return
    state = activateTab(state, id)
    changed()
    // A background (or sleeping) tab gets its page the first time it is shown.
    const url = pendingLoad(state, created)
    if (url) deps.load(url)
  }

  function open(request: TabRequest): void {
    const opened = openTab(state, request, nextId)
    state = opened.state
    changed()
    const needsPage = opened.created && request.url !== '' && !request.background
    if (needsPage) deps.load(request.url)
  }

  const closeOne = (tab: WebTab): void => {
    if (created.delete(tab.id)) invoke('web_panel_close', { id: nativeId(tab) }).catch(() => {})
    if (shownNative === nativeId(tab)) shownNative = null
    state = closeTab(state, tab.id)
    // A browser keeps one tab open: closing the last leaves a blank one.
    if (!state.tabs.length) state = openTab(state, blank(), nextId).state
    changed()
  }

  const navigate = (url: string, userAgent: string | null): void => {
    const tab = active()
    state = followTab(state, tab.id, url)
    const id = nativeId(tab)
    invoke('web_panel_navigate', { id, url, ...deps.getRect(), userAgent, session: tab.session ?? null }).catch(() => {})
    created.add(tab.id)
    // Navigating shows and places the native view itself.
    shownNative = id
    bounds.reset()
    render()
    apply()
  }

  const onLoaded = (loaded: Loaded): void => {
    for (const tab of state.tabs) {
      if (nativeId(tab) !== loaded.id) continue
      const next = followedUrl(tab.url, loaded.url)
      if (!next) return
      state = followTab(state, tab.id, next)
      render()
      deps.onFollowed({ ...tab, url: next })
      return
    }
  }
  const unlisten = listen<Loaded>('web-panel://loaded', e => onLoaded(e.payload))

  const onNewWindow = (opened: OpenedWindow): void => {
    for (const tab of state.tabs) {
      if (nativeId(tab) !== opened.opener) continue
      open(openedFrom(tab, opened.url))
      return
    }
  }
  const unlistenNewWindow = listen<OpenedWindow>('web-panel://new-window', e => onNewWindow(e.payload))

  // A sleeping tab keeps its address; its process goes, and its page loads
  // again when it is shown.
  const sleepIdle = (): void => {
    const asleep = tabsToSleep({ tabs: state.tabs, active: state.active, lastShown, loaded: created, now: Date.now() })
    for (const id of asleep) {
      created.delete(id)
      invoke('web_panel_close', { id: `${deps.panelId}-${id}` }).catch(() => {})
    }
  }
  const sleepTimer = setInterval(sleepIdle, SLEEP_CHECK_MS)

  render()

  return {
    strip,
    active,
    open,
    navigate,
    reload: () => {
      const tab = active()
      if (!created.has(tab.id)) return
      invoke('web_panel_reload', { id: nativeId(tab) }).catch(() => {})
    },
    inspect: () => {
      const tab = active()
      if (!created.has(tab.id)) return
      invoke('web_panel_inspect', { id: nativeId(tab) }).catch(() => {})
    },
    setShown: shown => { panelShown = shown; apply() },
    setOnScreen: shown => { onScreen = shown; tellSight() },
    requestBounds: () => { if (shownNative) bounds.request() },
    hasPages: () => hasPages(state),
    dispose: () => {
      unlisten.then(stop => stop()).catch(() => {})
      unlistenNewWindow.then(stop => stop()).catch(() => {})
      unlistenFocus.then(stop => stop()).catch(() => {})
      clearInterval(sleepTimer)
      for (const tab of state.tabs) {
        if (created.has(tab.id)) invoke('web_panel_close', { id: nativeId(tab) }).catch(() => {})
      }
    },
  }
}
