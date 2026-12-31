import { icon } from '../../ui/helpers/icons'
import { reviewT } from './i18n'

// The head of a page Tech Review shows over its diff: back to the diff, and
// the branch it is about.
export function reviewPageHead(onBack: () => void): { head: HTMLElement; label: HTMLElement } {
  const head = document.createElement('div')
  head.className = 'review-page-head'
  const back = Object.assign(document.createElement('button'), { className: 'review-page-back', innerHTML: `${icon('arrow-left')} ${reviewT('backToDiff')}` })
  back.addEventListener('click', onBack)
  const label = Object.assign(document.createElement('span'), { className: 'review-page-branch' })
  head.append(back, label)
  return { head, label }
}
