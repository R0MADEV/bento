import { open as openUrl } from '@tauri-apps/plugin-shell'
import { getUiZoom, toLayoutPixels } from '../../ui/helpers/zoom'
import { esc } from './reviewFormat'

export type StatusCheck = {
  name?: string
  workflowName?: string
  conclusion?: string | null
  state?: string
  context?: string
  targetUrl?: string
}

// How a check's conclusion is drawn: passed, failed, or still pending.
function checkLook(conclusion: string): { cls: string; icon: string } {
  const isOk = conclusion === 'SUCCESS' || conclusion === 'COMPLETED'
  if (isOk) return { cls: 'ci-ok', icon: '✓' }
  const isFail = ['FAILURE', 'ERROR', 'TIMED_OUT', 'CANCELLED'].includes(conclusion)
  if (isFail) return { cls: 'ci-fail', icon: '✗' }
  return { cls: 'ci-pending', icon: '⟳' }
}

// The dropdown with the CI checks status, anchored to the badge that
// opens it. It lives outside the panel because it only needs the rollup and an anchor.
export function showReviewCiPopover(root: HTMLElement, checks: StatusCheck[], anchor: HTMLElement): void {
    root.querySelectorAll('.review-ci-popover').forEach(el => el.remove())
    if (!checks.length) return
    const popover = document.createElement('div')
    popover.className = 'review-ci-popover'
    for (const c of checks) {
      const name = c.name ?? c.workflowName ?? c.context ?? 'Check'
      const look = checkLook((c.conclusion ?? c.state ?? '').toUpperCase())
      const item = document.createElement('div')
      item.className = 'review-ci-check'
      item.innerHTML = `<span class="review-ci-check-icon ${look.cls}">${look.icon}</span><span class="review-ci-check-name">${esc(name)}</span>`
      if (c.targetUrl) {
        item.style.cursor = 'pointer'
        item.addEventListener('click', () => openUrl(c.targetUrl!).catch(() => {}))
      }
      popover.append(item)
    }
    const anchorRect = anchor.getBoundingClientRect()
    const rootRect = root.getBoundingClientRect()
    const zoom = getUiZoom()
    popover.style.top = `${toLayoutPixels(anchorRect.bottom - rootRect.top, zoom) + 4}px`
    popover.style.left = `${toLayoutPixels(anchorRect.left - rootRect.left, zoom)}px`
    root.append(popover)
    const close = (e: MouseEvent): void => {
      if (!popover.contains(e.target as Node)) { popover.remove(); document.removeEventListener('click', close) }
    }
    setTimeout(() => document.addEventListener('click', close), 0)
  }
