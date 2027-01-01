import { saveRegionZoom, savedRegionZoom, zoomAfter } from '../../core/workspace/panelZoom'
import { ZOOM_CHANGE, ZOOM_REGION, zoomOf } from './zoom'

// Cmd + / - / 0 zoom the region being used (a sidebar, the center, a dock,
// or a whole panel without columns), never the whole app. The region keeps
// its box: styles.css applies `--region-zoom` to its children only, and
// terminals undo it with `--region-unzoom` and grow their font instead.

export { ZOOM_CHANGE }

let lastPointerRegion: HTMLElement | null = null

function applyZoom(region: HTMLElement, zoom: number): void {
  region.style.setProperty('--region-zoom', String(zoom))
  region.style.setProperty('--region-unzoom', String(1 / zoom))
  region.toggleAttribute('data-zoomed', zoom !== 1)
}

/** Makes `element` a zoomable region remembered under `key`, e.g. "review.sidebar". */
export function markZoomRegion(element: HTMLElement, key: string): void {
  element.dataset.zoomRegion = key
  applyZoom(element, savedRegionZoom(key))
}

/**
 * Makes a whole panel a region under `key`. One with columns (marked
 * already, or the shared sidebar's, marked once in the page) zooms column by
 * column: a zoom it kept as a whole is not put back on it.
 */
export function markPanelZoomRegion(element: HTMLElement, key: string): void {
  element.dataset.zoomRegion = key
  element.dataset.zoomPanel = ''
  const hasColumns = element.querySelector(`${ZOOM_REGION}, .cs-sidebar`) !== null
  if (hasColumns) return
  applyZoom(element, savedRegionZoom(key))
}

/**
 * A whole panel that turned out to have columns (one loaded later, marked
 * while still an empty box) stops zooming as a whole: its columns zoom, and
 * a terminal undoes only its column's zoom. What it kept is left saved.
 */
export function dropPanelZoom(inside: HTMLElement): void {
  const panel = inside.closest<HTMLElement>('[data-zoom-panel]')
  if (!panel?.style.getPropertyValue('--region-zoom')) return
  panel.style.removeProperty('--region-zoom')
  panel.style.removeProperty('--region-unzoom')
  panel.removeAttribute('data-zoomed')
  // Its terminals measure their cells again.
  document.dispatchEvent(new CustomEvent(ZOOM_CHANGE))
}

function regionOf(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null
  return target.closest<HTMLElement>(ZOOM_REGION)
}

/** The region the focus is in, else the one last clicked. */
function activeRegion(): HTMLElement | null {
  const focused = regionOf(document.activeElement)
  if (focused) return focused
  if (lastPointerRegion?.isConnected) return lastPointerRegion
  return null
}

function zoomActiveRegion(e: KeyboardEvent): void {
  if (!e.metaKey && !e.ctrlKey) return
  const region = activeRegion()
  if (!region) return
  // A view made of columns zooms column by column, never as a whole.
  if (region.querySelector(ZOOM_REGION)) return
  const next = zoomAfter(e.key, zoomOf(region))
  if (next === null) return
  e.preventDefault()
  applyZoom(region, next)
  saveRegionZoom(region.dataset.zoomRegion ?? '', next)
  document.dispatchEvent(new CustomEvent(ZOOM_CHANGE))
}

/** Follows where the user is and zooms that region on Cmd + / - / 0. */
export function trackZoomRegions(doc: Document): () => void {
  const onPointerDown = (e: Event): void => { lastPointerRegion = regionOf(e.target) }
  doc.addEventListener('pointerdown', onPointerDown, true)
  doc.addEventListener('keydown', zoomActiveRegion, true)
  return () => {
    doc.removeEventListener('pointerdown', onPointerDown, true)
    doc.removeEventListener('keydown', zoomActiveRegion, true)
    lastPointerRegion = null
  }
}
