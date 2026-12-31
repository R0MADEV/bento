import { t as i18nT } from '../../i18n'
import type { TabRequest } from '../../core/web/webTabs'
import { icon } from '../../ui/helpers/icons'

// What a worktree browser shows on a tab without a page (every tab closed, a
// new one): the worktree's pages to open, looked for again on demand, never
// a blank dead end. Which pages it has is the core's; this only paints.

export interface EmbeddedEmpty {
  element: HTMLElement
  // Looks for the worktree's pages and paints them.
  refresh: () => Promise<void>
  hide: () => void
}

export function createEmbeddedEmpty(findPages: () => Promise<TabRequest[]>, openPage: (request: TabRequest) => void): EmbeddedEmpty {
  const element = document.createElement('div')
  element.className = 'embedded-web-empty'
  element.hidden = true
  let generation = 0

  const line = (text: string, className: string): HTMLElement => Object.assign(document.createElement('div'), { className, textContent: text })

  const paint = (pages: TabRequest[]): void => {
    const rows: HTMLElement[] = []
    if (!pages.length) rows.push(line(i18nT('web.noPagesYet'), 'embedded-web-empty-note'))
    if (pages.length) rows.push(line(i18nT('web.worktreePages'), 'embedded-web-empty-title'))
    for (const page of pages) {
      const button = Object.assign(document.createElement('button'), { className: 'embedded-web-page', textContent: page.title ? `${page.title} — ${page.url}` : page.url })
      button.addEventListener('click', () => openPage({ ...page, background: false }))
      rows.push(button)
    }
    const again = Object.assign(document.createElement('button'), { className: 'embedded-web-again', innerHTML: `${icon('refresh')} ${i18nT('web.findPagesAgain')}` })
    again.addEventListener('click', () => { void refresh() })
    rows.push(again)
    element.replaceChildren(...rows)
  }

  async function refresh(): Promise<void> {
    const mine = ++generation
    element.hidden = false
    element.replaceChildren(line(i18nT('web.lookingForPages'), 'embedded-web-empty-note'))
    const found = await findPages().catch(() => [] as TabRequest[])
    if (mine !== generation) return
    const withPage: TabRequest[] = []
    for (const request of found) {
      if (request.url) withPage.push(request)
    }
    paint(withPage)
  }

  const hide = (): void => {
    generation += 1
    element.hidden = true
  }

  return { element, refresh, hide }
}
