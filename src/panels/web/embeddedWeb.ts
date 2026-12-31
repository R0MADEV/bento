import { open as openUrl } from '@tauri-apps/plugin-shell'
import { WEB_OVERLAY } from '../../ui/helpers/webOverlay'
import { t as i18nT } from '../../i18n'
import { isWebviewVisible } from '../../core/web/webviewVisibility'
import { requestWebTab } from '../../core/web/openRequests'
import type { TabRequest, WebTab } from '../../core/web/webTabs'
import { icon } from '../../ui/helpers/icons'
import { createWebTabsView, type WebTabsView } from './webTabsView'
import { normalizeUrl } from '../../core/web/normalizeUrl'
import { createEmbeddedEmpty } from './embeddedEmpty'

// Bento's browser inside another panel's detail (a task's page, the page of
// the branch under review): the web panel's tabs, each a native webview in the
// worktree's own session, with a slim bar. It hides itself whenever its place
// is not on screen (another detail, a hidden panel, a menu over it).

export interface EmbeddedWeb {
  element: HTMLElement
  // Opens the requests, each in its tab (the first loads now).
  open: (requests: TabRequest[]) => void
  // The panel holding it went off screen, or came back.
  pause: () => void
  resume: () => void
  // Whether it has any page open: one opened before its stack served
  // anything has none, and looks for its pages again.
  hasPages: () => boolean
  // Closes its webviews.
  dispose: () => void
}

let embedded = 0

// The worktree a browser is: its session, and how its pages are found.
export interface EmbeddedWorktree {
  session: string
  findPages: () => Promise<TabRequest[]>
}

export function createEmbeddedWeb(host: string, worktree?: EmbeddedWorktree): EmbeddedWeb {
  const panelId = `embedded-${host}-${++embedded}`
  const root = document.createElement('div')
  root.className = 'embedded-web'

  const bar = document.createElement('div')
  bar.className = 'embedded-web-bar'
  const address = Object.assign(document.createElement('input'), { className: 'embedded-web-url', type: 'text', spellcheck: false, placeholder: i18nT('web.typeAddress') })
  const button = (name: string, title: string, onClick: () => void): HTMLButtonElement => {
    const element = Object.assign(document.createElement('button'), { className: 'web-bar-btn', title, innerHTML: icon(name) })
    element.addEventListener('click', onClick)
    return element
  }

  const content = document.createElement('div')
  content.className = 'embedded-web-content'

  const showUrl = (url: string): void => {
    if (document.activeElement !== address) address.value = url
    address.title = url
  }

  const getRect = () => {
    const rect = content.getBoundingClientRect()
    return { rectX: rect.left, rectY: rect.top, width: rect.width, height: rect.height }
  }
  // A tab without a page shows the worktree's pages instead of a blank.
  const empty = createEmbeddedEmpty(worktree?.findPages ?? (async () => []), request => tabs.open(request))
  const followEmpty = (tab: WebTab): void => {
    if (tab.url) { empty.hide(); return }
    void empty.refresh()
  }
  const tabs: WebTabsView = createWebTabsView({
    panelId,
    getRect,
    onActive: (tab: WebTab) => { showUrl(tab.url); followEmpty(tab) },
    onFollowed: (tab: WebTab) => { if (tab.id === tabs.active().id) { showUrl(tab.url); followEmpty(tab) } },
    load: url => { showUrl(url); empty.hide(); tabs.navigate(url, null) },
    session: worktree?.session,
  })
  address.addEventListener('keydown', async event => {
    if (event.key !== 'Enter' || !address.value.trim()) return
    const url = await normalizeUrl(address.value)
    showUrl(url)
    empty.hide()
    tabs.navigate(url, null)
    address.blur()
  })

  const activeUrl = (): string => tabs.active().url
  bar.append(
    address,
    button('refresh', i18nT('web.reloadPage'), () => tabs.reload()),
    button('code', i18nT('web.inspect'), () => tabs.inspect()),
    button('web', i18nT('web.openInWebPanel'), () => {
      const tab = tabs.active()
      if (tab.url) requestWebTab({ url: tab.url, title: tab.title, session: tab.session })
    }),
    button('external-link', i18nT('web.openInSystemBrowser'), () => {
      const url = activeUrl()
      if (url) openUrl(url).catch(() => {})
    }),
  )
  content.append(empty.element)
  root.append(tabs.strip, bar, content)

  // On screen: its place intersects, nothing hides it, its panel is shown,
  // no menu covers it (the native view paints over the DOM).
  let intersecting = false
  let suppressed = false
  let paused = false
  const reevaluate = (): void => {
    const style = getComputedStyle(content)
    const snapshot = { intersecting, visibility: style.visibility, display: style.display, opacity: style.opacity }
    const onScreen = !paused && isWebviewVisible({ ...snapshot, suppressed: false })
    tabs.setShown(onScreen && !suppressed)
    tabs.setOnScreen(onScreen)
  }
  const onOverlay = (event: Event): void => {
    suppressed = (event as CustomEvent<boolean>).detail
    reevaluate()
  }
  window.addEventListener(WEB_OVERLAY, onOverlay)

  const resizeObserver = new ResizeObserver(() => tabs.requestBounds())
  resizeObserver.observe(content)
  // A hidden session keeps the box (visibility:hidden on its ancestor):
  // watched by its class, as the web panel does.
  let sessionObserver: MutationObserver | undefined
  const observeSession = (): void => {
    if (sessionObserver) return
    const session = content.closest('.session-instance')
    if (!session) return
    sessionObserver = new MutationObserver(reevaluate)
    sessionObserver.observe(session, { attributes: true, attributeFilter: ['class'] })
    resizeObserver.observe(session)
  }
  const intersectionObserver = new IntersectionObserver(entries => {
    intersecting = entries[0]?.isIntersecting ?? false
    observeSession()
    reevaluate()
  }, { threshold: 0 })
  intersectionObserver.observe(content)

  return {
    element: root,
    open: requests => {
      for (const request of requests) tabs.open(request)
      followEmpty(tabs.active())
    },
    hasPages: () => tabs.hasPages(),
    pause: () => { paused = true; reevaluate() },
    resume: () => { paused = false; reevaluate() },
    dispose: () => {
      resizeObserver.disconnect()
      intersectionObserver.disconnect()
      sessionObserver?.disconnect()
      window.removeEventListener(WEB_OVERLAY, onOverlay)
      tabs.dispose()
    },
  }
}
