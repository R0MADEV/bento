import { taskT } from './i18n'
import { renderPatchHtml } from './TaskCodeView'
import type { PatchFile } from '../../core/git/diffStats'

// The changes coming in, file by file, as the core cut and counted them
// (`bento_review::changes::patch_files`); only the chosen ones when some were.
export function buildIncomingChangesView(patchFiles: PatchFile[], selectedFiles: string[] | undefined, note: (text: string, cls?: string) => HTMLElement): HTMLElement {
  const section = document.createElement('section')
  section.className = 'tasks-fixup-incoming'
  const selected = selectedFiles ? new Set(selectedFiles) : null
  const shown: PatchFile[] = []
  for (const file of patchFiles) {
    const isUnselected = selected !== null && !selected.has(file.file)
    if (isUnselected) continue
    shown.push(file)
  }
  section.appendChild(Object.assign(document.createElement('h3'), { className: 'tasks-fixup-incoming-title', textContent: taskT('incomingChanges', { count: shown.length }) }))
  for (const file of shown) {
    const details = document.createElement('details'); details.className = 'tasks-diff-file'; details.open = shown.length === 1
    const summary = document.createElement('summary'); summary.className = 'tasks-diff-summary'
    const stats = Object.assign(document.createElement('span'), { className: 'tasks-diff-stats' })
    if (file.additions) stats.innerHTML += `<span class="tasks-diff-add">+${file.additions}</span>`
    if (file.deletions) stats.innerHTML += `<span class="tasks-diff-del">-${file.deletions}</span>`
    summary.append(Object.assign(document.createElement('span'), { className: 'tasks-diff-name', textContent: file.file }), stats)
    details.append(summary, Object.assign(document.createElement('pre'), { className: 'tasks-diff-body', innerHTML: renderPatchHtml(file.chunk) }))
    section.appendChild(details)
  }
  if (!shown.length) section.appendChild(note(taskT('noSelectedTextDiff'), 'db-detail-hint'))
  return section
}
