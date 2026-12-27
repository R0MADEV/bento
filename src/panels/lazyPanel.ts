import type { PanelInstance, PanelApi } from './registry'
import { t as i18nT } from '../i18n'

// Defers loading a panel's module until it is instantiated: the initial
// bundle doesn't drag in heavy dependencies (xterm, hls.js) from panels the
// user may never open. Returns a container instantly and mounts the real
// panel when its dynamic import() resolves, proxying the contract.
export interface LazyPanelOptions {
  /// Wait to load while the host says the panel is hidden (a saved panel in a
  /// tab behind another): it loads the first time it is shown. A panel the
  /// host says nothing about loads on its own, right after it is created.
  deferWhileHidden?: boolean
}

export function lazyPanel(load: () => Promise<PanelInstance>, options: LazyPanelOptions = {}): PanelInstance {
  const element = document.createElement('div')
  element.className = 'panel-lazy'

  let inner: PanelInstance | undefined
  let disposed = false
  let titleCb: ((title: string) => void) | undefined
  let readyApi: PanelApi | undefined
  let pendingVisibility: boolean | undefined
  let started = false

  const start = (): void => {
    if (started || disposed) return
    started = true
    begin()
  }
  if (options.deferWhileHidden) {
    // After the host's first word, which comes right after creation.
    queueMicrotask(() => { if (pendingVisibility !== false) start() })
  } else {
    start()
  }

  function begin(): void {
  load().then(instance => {
    if (disposed) { instance.dispose?.(); return }
    inner = instance
    element.replaceChildren(instance.element)
    if (titleCb) instance.onTitleChange?.(titleCb)
    if (readyApi) instance.onReady?.(readyApi)
    // If the panel was hidden while its module was still loading, apply the
    // last known visibility now so it doesn't start active while off-screen.
    if (pendingVisibility === false) instance.onVisibilityChange?.(false)
    instance.fit?.()
  }).catch(error => {
    if (disposed) return
    element.classList.add('panel-load-error')
    element.textContent = `${i18nT('common.couldNotLoadPanel')}${String(error)}`
  })
  }

  return {
    element,
    fit: () => inner?.fit?.(),
    focus: () => inner?.focus?.(),
    dispose: () => { disposed = true; inner?.dispose?.() },
    // Remembers the callback until the panel loads; then re-registers it.
    onTitleChange: cb => { titleCb = cb; return () => { titleCb = undefined } },
    onReady: api => { readyApi = api; inner?.onReady?.(api) },
    onVisibilityChange: (visible) => {
      pendingVisibility = visible
      if (visible) start()
      inner?.onVisibilityChange?.(visible)
    },
    getCwd: () => inner?.getCwd?.(),
  }
}
