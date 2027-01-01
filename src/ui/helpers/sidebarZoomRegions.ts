import { ZOOM_REGION } from './zoom'
import { dropPanelZoom, markZoomRegion } from './zoomRegions'

// Every panel built on the shared collapsible sidebar zooms column by column,
// as Tasks and Review do: its sidebar is one region and what sits beside it
// another. Marked once the sidebar is in the page, where its row and the
// panel it belongs to are known; a column the panel named itself is left as
// it is.

const RESIZER = 'resizable-pane-handle'
/** How long a sidebar is waited for to be put in the page; one never put there is dropped. */
const WAIT_MS = 10_000

/** The key its regions hang from: the region it sits in, else its own storage key. */
function baseKey(sidebar: HTMLElement, storageKey: string): string {
  const owner = sidebar.parentElement?.closest<HTMLElement>(ZOOM_REGION)
  const ownerKey = owner?.dataset.zoomRegion
  if (ownerKey) return ownerKey
  return storageKey.replace(/^bento\./, '').replace(/\.sidebar$/, '')
}

/** Whether `column` is one the sidebar should make a region of. */
function isContentColumn(column: HTMLElement, sidebar: HTMLElement): boolean {
  if (column === sidebar) return false
  if (column.classList.contains(RESIZER) || column.classList.contains('cs-sidebar')) return false
  const isNamed = Boolean(column.dataset.zoomRegion) || column.querySelector(ZOOM_REGION) !== null
  return !isNamed
}

function markColumns(sidebar: HTMLElement, storageKey: string): void {
  const row = sidebar.parentElement
  if (!row) return
  const base = baseKey(sidebar, storageKey)
  dropPanelZoom(row)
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

// The sidebars made but not yet in the page, with when they stop being
// waited for. One observer of the page for all of them, only while any waits.
const waiting = new Map<HTMLElement, { storageKey: string; until: number }>()
let observer: MutationObserver | null = null

function markThoseInThePage(): void {
  const now = Date.now()
  for (const [sidebar, wait] of waiting) {
    if (sidebar.isConnected) {
      waiting.delete(sidebar)
      markColumns(sidebar, wait.storageKey)
      continue
    }
    if (now > wait.until) waiting.delete(sidebar)
  }
  if (waiting.size > 0) return
  observer?.disconnect()
  observer = null
}

/** Makes `sidebar` and the columns beside it zoom regions once it is in the page. */
export function markSidebarColumns(sidebar: HTMLElement, storageKey: string): void {
  waiting.set(sidebar, { storageKey, until: Date.now() + WAIT_MS })
  // Put in the page in the same task it was made in: no mutation is left to hear.
  requestAnimationFrame(markThoseInThePage)
  if (observer) return
  observer = new MutationObserver(markThoseInThePage)
  observer.observe(document, { childList: true, subtree: true })
}
