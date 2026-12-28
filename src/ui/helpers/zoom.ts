// A region's zoom is a CSS `zoom` on its content (`zoomRegions`), so inside
// it the pointer is in screen pixels while the layout is in the region's
// own: what is positioned inside one converts with these.

/** What a zoom region is marked with (`markZoomRegion`). */
export const ZOOM_REGION = '[data-zoom-region]'

/** Sent on the document when a region's zoom changes, so terminals refit. */
export const ZOOM_CHANGE = 'bento:zoom-change'

/** The zoom of the region `element` is in; 1 outside any. */
export function zoomOf(element: Element | null): number {
  const region = element?.closest<HTMLElement>(ZOOM_REGION)
  const raw = region?.style.getPropertyValue('--region-zoom') || '1'
  const zoom = Number.parseFloat(raw)
  return Number.isFinite(zoom) && zoom > 0 ? zoom : 1
}
