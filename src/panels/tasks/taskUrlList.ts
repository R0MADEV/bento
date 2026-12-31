import { open as openUrl } from '@tauri-apps/plugin-shell'
import { requestWebTab } from '../../core/web/openRequests'
import { worktreeTabRequest, type StackPage, type WorktreeRef } from '../../core/web/worktreeTab'
import { icon } from '../../ui/helpers/icons'
import { taskT } from './i18n'
import { annotatePages } from './taskPageChecks'

// The pages a worktree's stack serves. A click opens one in Bento's web panel,
// in the worktree's own tab and session; the arrow opens it in the system browser.
export function taskUrlList(pages: StackPage[], worktree: WorktreeRef): HTMLElement {
  const list = document.createElement('div')
  list.className = 'tasks-url-list'
  for (const page of pages) {
    const row = document.createElement('div')
    row.className = 'tasks-url-row'
    const link = Object.assign(document.createElement('a'), {
      className: 'tasks-url-link',
      href: '#',
      title: taskT('openInBento'),
      textContent: `${page.service} → ${page.url}`,
    })
    link.addEventListener('click', event => {
      event.preventDefault()
      requestWebTab(worktreeTabRequest(worktree, page, pages.length))
    })
    const outside = document.createElement('button')
    outside.className = 'tasks-url-outside'
    outside.title = taskT('openInBrowser')
    outside.innerHTML = icon('external-link')
    outside.addEventListener('click', () => { openUrl(page.url).catch(() => {}) })
    row.append(link, outside)
    list.appendChild(row)
  }
  annotatePages(list, pages, worktree)
  return list
}
