import { saveRegionZoom, savedRegionZoom, zoomAfter } from '../../core/workspace/panelZoom'
import { ZOOM_CHANGE, zoomOf } from './zoom'

// Cmd + / - / 0 zoom the region being used (a sidebar, the center, a dock,
// or a whole panel without columns), never the whole app. The region keeps
// its box: styles.css applies `--region-zoom` to its children only, and
// terminals undo it with `--region-unzoom` and grow their font instead.

const REGION = '[data-zoom-region]'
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

function regionOf(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null
  return target.closest<HTMLElement>(REGION)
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
  const next = zoomAfter(e.key, zoomOf(region))
  if (next === null) return
  // A view made of columns zooms column by column, never as a whole.
  if (region.querySelector(REGION)) return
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
