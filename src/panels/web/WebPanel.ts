import { t as i18nT } from '../../i18n'
import { WEB_OVERLAY } from '../../ui/helpers/webOverlay'
import { normalizeUrl, resolveTargetUrl } from '../../core/web/normalizeUrl'
import { isWebviewVisible } from '../../core/web/webviewVisibility'
import { onWebTabRequest } from '../../core/web/openRequests'
import type { WebTab } from '../../core/web/webTabs'
import { createWebTabsView } from './webTabsView'
import { resolveUserAgent, hostOf, getUaMode, setUaMode, type UaMode } from '../../core/web/userAgent'
import { addHistory, searchHistory, type HistoryEntry } from '../../core/web/history'
import { historyUrl, scrubHistory } from '../../core/web/historyUrl'
import { addBookmark, removeBookmark, isBookmarked, groupBookmarks, type Bookmark } from '../../core/web/bookmarks'
import { icon } from '../../ui/helpers/icons'

let webPanelCounter = 0

const readJson = <T>(key: string, fallback: T): T => {
  try { return JSON.parse(localStorage.getItem(key) ?? '') as T } catch { return fallback }
}

const UA_KEY = 'bento.web.ua'
const loadUaPrefs = (): Record<string, UaMode> => readJson(UA_KEY, {})
const saveUaPrefs = (prefs: Record<string, UaMode>): void =>
  localStorage.setItem(UA_KEY, JSON.stringify(prefs))

const HISTORY_KEY = 'bento.web.history'
const loadHistory = (): HistoryEntry[] => scrubHistory(readJson(HISTORY_KEY, []))
const saveHistory = (h: HistoryEntry[]): void => localStorage.setItem(HISTORY_KEY, JSON.stringify(h))

const BOOKMARKS_KEY = 'bento.web.bookmarks'
const loadBookmarks = (): Bookmark[] => readJson(BOOKMARKS_KEY, [])
const saveBookmarks = (b: Bookmark[]): void => localStorage.setItem(BOOKMARKS_KEY, JSON.stringify(b))

export function createWebPanel() {
  const panelId = `web-panel-${++webPanelCounter}`

  const root = document.createElement('div')
  root.className = 'web-panel'

  const bar = document.createElement('div')
  bar.className = 'web-bar'

  const input = document.createElement('input')
  input.className = 'web-url-input'
  input.type = 'url'
  input.placeholder = i18nT('web.urlPlaceholder')
  input.spellcheck = false

  const reloadBtn = document.createElement('button')
  reloadBtn.className = 'web-bar-btn'
  reloadBtn.title = i18nT('common.reload')
  reloadBtn.innerHTML = icon('refresh')

  const goBtn = document.createElement('button')
  goBtn.className = 'web-bar-btn'
  goBtn.title = i18nT('web.navigate')
  goBtn.innerHTML = icon('arrow-right')

  // Per-site engine: Chrome UA (WhatsApp etc.) vs native Safari (Google login).
  const uaSelect = document.createElement('select')
  uaSelect.className = 'web-ua-select'
  uaSelect.title = i18nT('web.engineForThisSite')
  ;([['chrome', 'Chrome'], ['default', 'Safari']] as const).forEach(([val, label]) => {
    const opt = document.createElement('option')
    opt.value = val
    opt.textContent = label
    uaSelect.appendChild(opt)
  })

  const starBtn = document.createElement('button')
  starBtn.className = 'web-bar-btn web-star'
  starBtn.title = i18nT('web.saveToFavorites')
  starBtn.innerHTML = icon('star')

  const bmBtn = document.createElement('button')
  bmBtn.className = 'web-bar-btn'
  bmBtn.title = i18nT('web.favorites')
  bmBtn.innerHTML = icon('bookmark')

  const inspectBtn = document.createElement('button')
  inspectBtn.className = 'web-bar-btn'
  inspectBtn.title = i18nT('web.inspect')
  inspectBtn.innerHTML = icon('code')

  bar.append(input, uaSelect, starBtn, bmBtn, reloadBtn, inspectBtn, goBtn)

  // Autocomplete from history, anchored under the URL input.
  const suggest = document.createElement('div')
  suggest.className = 'web-suggest hidden'
  bar.appendChild(suggest)

  // Bookmarks dropdown — shown above the native webview (which we hide while open).
  const menu = document.createElement('div')
  menu.className = 'web-bookmarks hidden'
  bar.appendChild(menu)

  // Inline "save bookmark" form — prompt() is unreliable in the Tauri webview.
  const savePop = document.createElement('div')
  savePop.className = 'web-save hidden'
  const groupInput = document.createElement('input')
  groupInput.className = 'web-save-input'
  groupInput.placeholder = i18nT('web.projectGroup')
  const saveOk = document.createElement('button')
  saveOk.className = 'web-bar-btn'
  saveOk.innerHTML = icon('star')
  saveOk.title = i18nT('common.save')
  savePop.append(groupInput, saveOk)
  bar.appendChild(savePop)

  const content = document.createElement('div')
  content.className = 'web-content'

  // Quick-launch grid of bookmarks, shown while no page is loaded.
  const empty = document.createElement('div')
  empty.className = 'web-empty'

  content.appendChild(empty)

  // The URL of the active tab ('' on a blank one).
  let currentUrl = ''
  let lastGroup = 'General'

  // Viewport-relative rect — add_child positions the webview window-relatively, no conversion needed
  const getRect = () => {
    const r = content.getBoundingClientRect()
    return { rectX: r.left, rectY: r.top, width: r.width, height: r.height }
  }

  const refreshStar = () => starBtn.classList.toggle('active', !!currentUrl && isBookmarked(loadBookmarks(), currentUrl))

  const navigate = async (raw: string): Promise<void> => {
    const url = await normalizeUrl(raw)
    currentUrl = url
    input.value = url
    suggest.classList.add('hidden')
    empty.classList.add('hidden')
    saveHistory(addHistory(loadHistory(), historyUrl(url), Date.now()))
    refreshStar()
    const mode = getUaMode(loadUaPrefs(), hostOf(url))
    uaSelect.value = mode
    tabs.navigate(url, resolveUserAgent(mode))
  }

  // Switching tabs: the bar, the engine and the bookmarks grid follow the tab.
  const onActive = (tab: WebTab): void => {
    currentUrl = tab.url
    input.value = tab.url
    suggest.classList.add('hidden')
    empty.classList.toggle('hidden', tab.url !== '')
    if (tab.url) uaSelect.value = getUaMode(loadUaPrefs(), hostOf(tab.url))
    refreshStar()
  }

  // A link or redirect inside the web: the bar, history and star follow it.
  const onFollowed = (tab: WebTab): void => {
    saveHistory(addHistory(loadHistory(), historyUrl(tab.url), Date.now()))
    if (tab.id !== tabs.active().id) return
    currentUrl = tab.url
    if (document.activeElement !== input) input.value = tab.url
    refreshStar()
  }

  const tabs = createWebTabsView({ panelId, getRect, onActive, onFollowed, load: url => navigate(url) })
  root.append(tabs.strip, bar, content)
  // Other panels (a task's stack) open their pages here, each in its tab.
  const stopRequests = onWebTabRequest(request => tabs.open(request))

  // Changing the engine saves it for this host and reloads (Rust recreates the webview).
  uaSelect.addEventListener('change', () => {
    if (!currentUrl) return
    saveUaPrefs(setUaMode(loadUaPrefs(), hostOf(currentUrl), uaSelect.value as UaMode))
    navigate(currentUrl)
  })

  const targetUrl = (): Promise<string> => resolveTargetUrl(currentUrl, input.value)

  const closeOverlays = (): void => {
    savePop.classList.add('hidden')
    menu.classList.add('hidden')
    menuOpen = false
    reevaluate()
  }

  starBtn.addEventListener('click', async e => {
    e.stopPropagation()
    const url = await targetUrl()
    if (!url) return
    const bookmarks = loadBookmarks()
    const existing = bookmarks.find(b => b.url === url)
    if (existing) {
      saveBookmarks(removeBookmark(bookmarks, existing.id))
      refreshStar()
      renderEmpty()
      return
    }
    // Open the inline form above the webview to ask for the group.
    menu.classList.add('hidden')
    savePop.classList.remove('hidden')
    menuOpen = true
    reevaluate()
    groupInput.value = lastGroup
    groupInput.focus()
    groupInput.select()
  })

  const confirmSave = async (): Promise<void> => {
    const url = await targetUrl()
    const group = groupInput.value.trim() || 'General'
    if (url) {
      saveBookmarks(addBookmark(loadBookmarks(), { id: Date.now().toString(36), url, title: hostOf(url), group }))
      lastGroup = group
    }
    closeOverlays()
    refreshStar()
    renderEmpty()
  }
  saveOk.addEventListener('click', confirmSave)
  groupInput.addEventListener('keydown', e => {
    if (e.key === 'Enter') confirmSave()
    if (e.key === 'Escape') closeOverlays()
    e.stopPropagation()
  })

  input.addEventListener('input', () => {
    const matches = searchHistory(loadHistory(), input.value)
    if (!matches.length) { suggest.classList.add('hidden'); return }
    suggest.innerHTML = ''
    matches.forEach(m => {
      const item = document.createElement('button')
      item.className = 'web-suggest-item'
      item.textContent = m.url
      item.addEventListener('click', () => navigate(m.url))
      suggest.appendChild(item)
    })
    suggest.classList.remove('hidden')
  })
  input.addEventListener('blur', () => setTimeout(() => suggest.classList.add('hidden'), 150))

  const renderGroups = (container: HTMLElement, onPick: (url: string) => void): void => {
    container.innerHTML = ''
    const groups = groupBookmarks(loadBookmarks())
    if (!groups.length) {
      const hint = Object.assign(document.createElement('div'), {
        className: 'web-empty-hint',
        textContent: i18nT('web.enterAUrlOrSaveFavoritesWithTo'),
      })
      container.replaceChildren(hint)
      return
    }
    groups.forEach(g => {
      const section = document.createElement('div')
      section.className = 'web-empty-group'
      const title = document.createElement('div')
      title.className = 'web-empty-group-title'
      title.textContent = g.group
      const grid = document.createElement('div')
      grid.className = 'web-empty-grid'
      g.items.forEach(b => {
        const tile = document.createElement('button')
        tile.className = 'web-empty-tile'
        tile.textContent = b.title
        tile.title = b.url
        tile.addEventListener('click', () => onPick(b.url))
        grid.appendChild(tile)
      })
      section.append(title, grid)
      container.appendChild(section)
    })
  }
  const renderEmpty = () => renderGroups(empty, navigate)
  renderEmpty()

  bmBtn.addEventListener('click', e => {
    e.stopPropagation()
    if (!menu.classList.contains('hidden')) { closeOverlays(); return }
    savePop.classList.add('hidden')
    renderGroups(menu, url => { closeOverlays(); navigate(url) })
    menu.classList.remove('hidden')
    menuOpen = true
    reevaluate()
  })
  const onDocClick = (e: MouseEvent): void => {
    if (!menuOpen) return
    const t = e.target as Node
    const insideOverlay = menu.contains(t) || savePop.contains(t) || bmBtn.contains(t) || starBtn.contains(t)
    if (!insideOverlay) closeOverlays()
  }
  window.addEventListener('click', onDocClick)

  // One native move per frame at most, and only when the rect really changed.
  const updateBounds = () => tabs.requestBounds()

  input.addEventListener('keydown', e => {
    if (e.key === 'Enter') { e.preventDefault(); navigate(input.value) }
    if (e.key === 'Escape') suggest.classList.add('hidden')
    e.stopPropagation()
  })
  goBtn.addEventListener('click', () => { if (input.value) navigate(input.value) })
  reloadBtn.addEventListener('click', () => tabs.reload())
  inspectBtn.addEventListener('click', () => tabs.inspect())

  // The native webview floats above the DOM, immune to CSS — it must be hidden
  // explicitly when the panel isn't visible. checkVisibility is computed from the
  // placeholder: intersection (display:none / viewport) + inherited visibility.
  let intersecting = true
  let suppressed = false
  let menuOpen = false
  let dockviewVisible = true
  const reevaluate = () => {
    const style = getComputedStyle(content)
    const visible = dockviewVisible && isWebviewVisible({
      intersecting,
      visibility: style.visibility,
      display: style.display,
      opacity: style.opacity,
      suppressed: suppressed || menuOpen,
    })
    tabs.setShown(visible)
    // Out of sight is the panel off screen, not a menu over it.
    tabs.setOnScreen(dockviewVisible && isWebviewVisible({
      intersecting,
      visibility: style.visibility,
      display: style.display,
      opacity: style.opacity,
      suppressed: false,
    }))
  }

  // DOM overlays (session popover, menus) must paint above the native webview;
  // they dispatch this so we hide the webview while they're shown.
  const onOverlay = (e: Event) => {
    suppressed = (e as CustomEvent<boolean>).detail
    reevaluate()
  }
  window.addEventListener(WEB_OVERLAY, onOverlay)

  const resizeObserver = new ResizeObserver(updateBounds)
  resizeObserver.observe(content)

  // display:none up the tree (dockview tab switch) flips intersection.
  const intersectionObserver = new IntersectionObserver(entries => {
    intersecting = entries[0]?.isIntersecting ?? true
    observeSession()
    reevaluate()
  }, { threshold: 0 })
  intersectionObserver.observe(content)

  // A hidden session sets visibility:hidden on the .session-instance ancestor,
  // which keeps the box (so intersection stays true) — watch its class to catch it.
  let sessionObserver: MutationObserver | undefined
  function observeSession() {
    if (sessionObserver) return
    const session = content.closest('.session-instance')
    if (!session) return
    sessionObserver = new MutationObserver(reevaluate)
    sessionObserver.observe(session, { attributes: true, attributeFilter: ['class'] })
    // The panel can move without changing size when the workspace around it
    // does (window resize, a sidebar folding): follow the workspace too.
    resizeObserver.observe(session)
  }

  return {
    element: root,
    fit: () => updateBounds(),
    focus: () => input.focus(),
    onVisibilityChange: (visible: boolean) => { dockviewVisible = visible; reevaluate() },
    dispose: () => {
      resizeObserver.disconnect()
      intersectionObserver.disconnect()
      sessionObserver?.disconnect()
      stopRequests()
      window.removeEventListener(WEB_OVERLAY, onOverlay)
      window.removeEventListener('click', onDocClick)
      tabs.dispose()
    },
  }
}
