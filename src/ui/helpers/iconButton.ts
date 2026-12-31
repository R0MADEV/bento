import { icon } from './icons'

// The icon buttons every panel uses: an action in a row (its click stays in
// the row), or a toolbar button named for screen readers.

export function rowAction(name: string, title: string, onClick: () => void): HTMLButtonElement {
  const button = document.createElement('button')
  button.className = 'docker-action'
  button.title = title
  button.innerHTML = icon(name)
  button.addEventListener('click', event => { event.stopPropagation(); onClick() })
  return button
}

export function toolButton(name: string, title: string, onClick: () => void): HTMLButtonElement {
  const button = document.createElement('button')
  button.className = 'tasks-icon-btn'
  button.title = title
  button.setAttribute('aria-label', title)
  button.innerHTML = icon(name)
  button.addEventListener('click', onClick)
  return button
}
