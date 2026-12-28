import { markZoomRegion } from './zoomRegions'

// Every panel built on the shared collapsible sidebar zooms column by column,
// as Tasks and Review do: its sidebar is one region and what sits beside it
// another. Marked once the sidebar is in the page, where its row and the
// panel it belongs to are known; a column the panel named itself is left as
// it is.

const REGION = '[data-zoom-region]'
const RESIZER = 'resizable-pane-handle'
/** How many frames to wait for the sidebar to be put in the page. */
const MAX_FRAMES = 600

/** The key its regions hang from: the region it sits in, else its own storage key. */
function baseKey(sidebar: HTMLElement, storageKey: string): string {
  const owner = sidebar.parentElement?.closest<HTMLElement>(REGION)
  const ownerKey = owner?.dataset.zoomRegion
  if (ownerKey) return ownerKey
  return storageKey.replace(/^bento\./, '').replace(/\.sidebar$/, '')
}

/** Whether `column` is one the sidebar should make a region of. */
function isContentColumn(column: HTMLElement, sidebar: HTMLElement): boolean {
  if (column === sidebar) return false
  if (column.classList.contains(RESIZER) || column.classList.contains('cs-sidebar')) return false
  const isNamed = Boolean(column.dataset.zoomRegion) || column.querySelector(REGION) !== null
  return !isNamed
}

function markColumns(sidebar: HTMLElement, storageKey: string): void {
  const row = sidebar.parentElement
  if (!row) return
  const base = baseKey(sidebar, storageKey)
  if (!sidebar.dataset.zoomRegion) markZoomRegion(sidebar, `${base}.sidebar`)
  let count = 0
  for (const column of Array.from(row.children)) {
    if (!(column instanceof HTMLElement)) continue
    if (!isContentColumn(column, sidebar)) continue
    count += 1
    const name = count === 1 ? 'content' : `content-${count}`
    markZoomRegion(column, `${base}.${name}`)
  }
}

/** Makes `sidebar` and the columns beside it zoom regions once it is in the page. */
export function markSidebarColumns(sidebar: HTMLElement, storageKey: string): void {
  let framesLeft = MAX_FRAMES
  const attempt = (): void => {
    if (sidebar.isConnected) {
      markColumns(sidebar, storageKey)
      return
    }
    framesLeft -= 1
    if (framesLeft > 0) requestAnimationFrame(attempt)
  }
  requestAnimationFrame(attempt)
}
