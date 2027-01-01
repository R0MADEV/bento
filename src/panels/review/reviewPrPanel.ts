import { reviewT } from './i18n'
import { icon } from '../../ui/helpers/icons'

// The PR panel under the changes folds down to its title line, so reviewing
// the diff gets the room back. Whether it was left folded is remembered.

const COLLAPSED_KEY = 'bento.review.prPanelCollapsed'
const COLLAPSED = 'collapsed'
// What inside the header does its own thing on a click: the PR link, the CI
// badge and the fold button itself.
const OWN_CLICK = 'a, button, .review-ci'

export function buildPrPanelHeader(commentBar: HTMLElement, prMetaEl: HTMLElement, store: Storage = localStorage): HTMLElement {
  const header = Object.assign(document.createElement('div'), { className: 'review-pr-header' })
  const toggle = Object.assign(document.createElement('button'), { className: 'review-pr-toggle', type: 'button' })
  toggle.innerHTML = icon('chevron-down')

  const show = (collapsed: boolean): void => {
    commentBar.classList.toggle(COLLAPSED, collapsed)
    toggle.setAttribute('aria-expanded', String(!collapsed))
    toggle.title = collapsed ? reviewT('showPrPanel') : reviewT('hidePrPanel')
  }
  const flip = (): void => {
    const collapsed = !commentBar.classList.contains(COLLAPSED)
    store.setItem(COLLAPSED_KEY, collapsed ? '1' : '0')
    show(collapsed)
  }

  toggle.addEventListener('click', e => { e.stopPropagation(); flip() })
  header.addEventListener('click', e => {
    if ((e.target as Element).closest(OWN_CLICK)) return
    flip()
  })
  header.append(toggle, prMetaEl)
  show(store.getItem(COLLAPSED_KEY) === '1')
  return header
}

/// Links in the PR's description and discussion open in the browser: followed
/// inside Bento they would replace the whole app.
export function openLinksOutside(el: HTMLElement, open: (url: string) => unknown): void {
  el.addEventListener('click', e => {
    const link = (e.target as Element).closest('a')
    if (!link) return
    e.preventDefault()
    const href = link.getAttribute('href')
    if (!href || href === '#') return
    open(href)
  })
}
