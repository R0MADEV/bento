import { parseFilePatch } from './taskPatch'
import { taskT } from './i18n'
import type { WorktreeChange } from '../../core/git/worktreeChanges'

interface ChangesFileOptions {
  // The file as the shared rule cut and counted it (`loadWorktreeChanges`).
  file: WorktreeChange
  checkedFiles: Set<string>
  selectedHunks: Map<string, Set<number>>
  // May have to ask the backend (the split rows), hence the promise.
  renderPatch: (raw: string, fileName: string) => string | Promise<string>
}

// Dispatched on an open file to paint it again, e.g. after the diff layout
// (unified / split) changes. Hunk selection lives in the maps, so it survives.
export const RERENDER_DIFF_EVENT = 'tasks:rerender-diff'


// The modifier class each change state paints with; plain for the rest.
const FILE_STATE_CLASS: Record<string, string> = {
  staged: ' tasks-file-state--staged',
  untracked: ' tasks-file-state--untracked',
}

export function buildChangesFileView(options: ChangesFileOptions): HTMLElement {
  const { file, checkedFiles, selectedHunks } = options
  const { patch: chunk, path: fileName, added: additions, removed: deletions } = file
  const details = document.createElement('details')
  details.className = 'tasks-diff-file'
  details.dataset.file = fileName
  const summary = document.createElement('summary')
  summary.className = 'tasks-diff-summary'
  const checkbox = Object.assign(document.createElement('input'), { type: 'checkbox', className: 'tasks-diff-check', title: taskT('includeCommit') })
  checkbox.addEventListener('change', () => {
    if (checkbox.checked) {
      checkedFiles.add(fileName); selectedHunks.delete(fileName)
      details.querySelectorAll<HTMLInputElement>('.tasks-hunk-check').forEach(input => { input.checked = true })
    } else {
      checkedFiles.delete(fileName)
      details.querySelectorAll<HTMLInputElement>('.tasks-hunk-check').forEach(input => { input.checked = false })
    }
    checkbox.indeterminate = false
  })
  checkbox.addEventListener('click', event => event.stopPropagation())
  const state = Object.assign(document.createElement('span'), {
    className: `tasks-file-state${FILE_STATE_CLASS[file.state] ?? ''}`,
    textContent: file.state,
  })
  const stats = document.createElement('span')
  stats.className = 'tasks-diff-stats'
  if (additions) stats.appendChild(Object.assign(document.createElement('span'), { className: 'tasks-diff-add', textContent: `+${additions}` }))
  if (deletions) stats.appendChild(Object.assign(document.createElement('span'), { className: 'tasks-diff-del', textContent: `-${deletions}` }))
  summary.append(checkbox, Object.assign(document.createElement('span'), { className: 'tasks-diff-name', textContent: fileName }), state, stats)

  const body = document.createElement('div')
  body.className = 'tasks-diff-body'
  body.appendChild(Object.assign(document.createElement('div'), { className: 'db-detail-hint', textContent: taskT('loadingCode') }))
  let rendered = false
  // Each paint gets a turn: one that resolves after a newer one started (the
  // layout switched meanwhile) is dropped instead of painting over it.
  let turn = 0
  const render = async (): Promise<void> => {
    rendered = true
    const mine = ++turn
    const patch = await parseFilePatch(chunk)
    const [headerHtml, ...hunkHtml] = await Promise.all(
      [patch.hunks.length ? patch.header : chunk, ...patch.hunks].map(raw => options.renderPatch(raw, fileName)),
    )
    if (mine !== turn) return
    body.replaceChildren()
    if (!patch.hunks.length) {
      body.appendChild(Object.assign(document.createElement('pre'), { className: 'tasks-diff-code', innerHTML: headerHtml }))
      return
    }
    body.appendChild(Object.assign(document.createElement('pre'), { className: 'tasks-diff-code tasks-diff-code--header', innerHTML: headerHtml }))
    patch.hunks.forEach((hunk, hunkIndex) => {
      const block = document.createElement('section')
      block.className = 'tasks-diff-hunk-block'
      const label = document.createElement('label')
      label.className = 'tasks-hunk-select'
      const hunkCheck = Object.assign(document.createElement('input'), { type: 'checkbox', className: 'tasks-hunk-check' })
      hunkCheck.checked = checkedFiles.has(fileName) || selectedHunks.get(fileName)?.has(hunkIndex) === true
      label.append(hunkCheck, document.createTextNode(` ${taskT('includeCommit')} · ${hunk.split('\n')[0] ?? hunkIndex + 1}`))
      hunkCheck.addEventListener('change', () => {
        const selected = selectedHunks.get(fileName) ?? (checkedFiles.has(fileName) ? new Set(patch.hunks.map((_, index) => index)) : new Set<number>())
        if (hunkCheck.checked) selected.add(hunkIndex); else selected.delete(hunkIndex)
        if (selected.size) selectedHunks.set(fileName, selected); else selectedHunks.delete(fileName)
        checkedFiles.delete(fileName)
        checkbox.checked = selected.size === patch.hunks.length
        checkbox.indeterminate = selected.size > 0 && !checkbox.checked
        if (checkbox.checked) { checkedFiles.add(fileName); selectedHunks.delete(fileName) }
      })
      block.append(label, Object.assign(document.createElement('pre'), { className: 'tasks-diff-code', innerHTML: hunkHtml[hunkIndex] }))
      body.appendChild(block)
    })
  }
  details.addEventListener('toggle', () => {
    if (!details.open || rendered) return
    void render()
  })
  // A closed file just repaints the next time it opens.
  details.addEventListener(RERENDER_DIFF_EVENT, () => {
    rendered = false
    if (details.open) void render()
  })
  details.append(summary, body)
  return details
}
