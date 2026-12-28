// Each region of a view (a sidebar, the center, a dock, a whole panel
// without columns) zooms on its own: Cmd + / - / 0 change the one being
// used, and each remembers its zoom under a key stable per panel kind.

const STEP = 0.1
const MIN = 0.5
const MAX = 4
const KEY_PREFIX = 'bento.zoom.region.'
/** Where whole panels kept their zoom, before each region had its own. */
const PANEL_PREFIX = 'bento.zoom.panel.'
/** Where the zoom of the whole app was kept, before each panel had its own. */
const GLOBAL_KEY = 'bento.zoom'

const clamp = (zoom: number): number => Math.max(MIN, Math.min(MAX, Math.round(zoom * 10) / 10))

/** The zoom after pressing `key` with Cmd at `current`; null for any other key. */
export function zoomAfter(key: string, current: number): number | null {
  if (key === '=' || key === '+') return clamp(current + STEP)
  if (key === '-') return clamp(current - STEP)
  if (key === '0') return 1
  return null
}

export function savedRegionZoom(key: string): number {
  const zoom = Number.parseFloat(localStorage.getItem(KEY_PREFIX + key) ?? '1')
  if (!Number.isFinite(zoom) || zoom <= 0) return 1
  return clamp(zoom)
}

export function saveRegionZoom(key: string, zoom: number): void {
  if (zoom === 1) {
    localStorage.removeItem(KEY_PREFIX + key)
    return
  }
  localStorage.setItem(KEY_PREFIX + key, String(clamp(zoom)))
}

/** Set once the old zooms were forgotten, so later starts skip it. */
const FORGOTTEN_KEY = 'bento.zoom.legacyForgotten'

/** The zooms of the whole app and of whole panels are gone: each region starts at its own. Once. */
export function forgetGlobalZoom(): void {
  if (localStorage.getItem(FORGOTTEN_KEY) === '1') return
  localStorage.setItem(FORGOTTEN_KEY, '1')
  localStorage.removeItem(GLOBAL_KEY)
  const stale: string[] = []
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i)
    if (key?.startsWith(PANEL_PREFIX)) stale.push(key)
  }
  for (const key of stale) localStorage.removeItem(key)
}
