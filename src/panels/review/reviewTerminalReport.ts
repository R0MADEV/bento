import { renderMarkdown } from '../../core/notes/renderMarkdown'
import { reviewT } from './i18n'

// The report of a review done in a terminal, above that terminal: what the
// agent is doing until it is written, then the report, foldable. In the
// center drawer it covered the files being reviewed, and the same report was
// already in the terminal beside it.

/** What the block shows: the honest status while it runs, the report once written. */
export interface TerminalReport {
  status?: string
  content?: string
  /** The branch (and commit) it is about. */
  meta?: string
}

export interface TerminalReportBlock {
  element: HTMLElement
  /** Shows `report`; null hides the block (another kind of review is shown). */
  show: (report: TerminalReport | null) => void
}

const FOLDED_KEY = 'bento.review.terminalReport.folded'

export function createTerminalReport(): TerminalReportBlock {
  const element = Object.assign(document.createElement('section'), { className: 'review-terminal-report hidden' })
  const header = Object.assign(document.createElement('div'), { className: 'review-terminal-report-header' })
  const toggle = Object.assign(document.createElement('button'), { className: 'review-terminal-report-toggle', type: 'button' })
  const meta = Object.assign(document.createElement('span'), { className: 'review-terminal-report-meta' })
  const body = Object.assign(document.createElement('div'), { className: 'review-terminal-report-body review-drawer-result' })
  header.append(toggle, meta)
  element.append(header, body)

  const paintFold = (): void => {
    const folded = localStorage.getItem(FOLDED_KEY) === '1'
    element.classList.toggle('folded', folded)
    toggle.textContent = `${folded ? '▸' : '▾'} ${reviewT('report')}`
  }
  toggle.addEventListener('click', () => {
    const folded = !element.classList.contains('folded')
    localStorage.setItem(FOLDED_KEY, folded ? '1' : '0')
    paintFold()
  })
  paintFold()

  const show = (report: TerminalReport | null): void => {
    element.classList.toggle('hidden', report === null)
    if (report === null) return
    meta.textContent = report.meta ?? ''
    if (report.content !== undefined) {
      body.innerHTML = renderMarkdown(report.content)
      return
    }
    body.replaceChildren(Object.assign(document.createElement('p'), { className: 'review-terminal-report-status', textContent: report.status ?? '' }))
  }

  return { element, show }
}
