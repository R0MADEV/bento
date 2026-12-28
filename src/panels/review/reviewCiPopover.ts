import { open as openUrl } from '@tauri-apps/plugin-shell'
import { zoomOf } from '../../ui/helpers/zoom'
import { esc } from './reviewFormat'
import type { ChecksReport } from './prChecks'
import type { CheckVerdict } from '../../generated/bindings/CheckVerdict'

/** A PR's checks, with the core's report on them (`bento_review::pr_checks`). */
export interface CiChecks {
  checks: Array<{ targetUrl?: string | null }>
  report: ChecksReport
}

const LOOK: Record<CheckVerdict, { cls: string; icon: string }> = {
  passed: { cls: 'ci-ok', icon: '✓' },
  failed: { cls: 'ci-fail', icon: '✗' },
  pending: { cls: 'ci-pending', icon: '⟳' },
}

// The dropdown with the CI checks status, anchored to the badge that
// opens it. It lives outside the panel because it only needs the rollup and an anchor.
export function showReviewCiPopover(root: HTMLElement, { checks, report }: CiChecks, anchor: HTMLElement): void {
    root.querySelectorAll('.review-ci-popover').forEach(el => el.remove())
    if (!checks.length) return
    const popover = document.createElement('div')
    popover.className = 'review-ci-popover'
    for (const [index, c] of checks.entries()) {
      const name = report.names[index] || 'Check'
      const look = LOOK[report.verdicts[index] ?? 'passed']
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
    const zoom = zoomOf(root)
    // The pointer is in screen pixels, the popover in the region's own.
    popover.style.top = `${(anchorRect.bottom - rootRect.top) / zoom + 4}px`
    popover.style.left = `${(anchorRect.left - rootRect.left) / zoom}px`
    root.append(popover)
    const close = (e: MouseEvent): void => {
      if (!popover.contains(e.target as Node)) { popover.remove(); document.removeEventListener('click', close) }
    }
    setTimeout(() => document.addEventListener('click', close), 0)
  }
