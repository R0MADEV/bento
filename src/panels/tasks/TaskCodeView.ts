

import type { CommitFile } from '../../core/git/gitTypes'
import type { DiffLine, SplitRow } from '../../core/git/splitDiff'
import { highlightCode, wordDiff } from '../review/reviewFormat'
import { taskT } from './i18n'

export function escapeCodeHtml(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

// The modifier a patch line paints with: added, removed or a hunk header; the
// file headers (+++/---) and context stay plain.
function patchLineClass(line: string): string {
  const isAdded = line.startsWith('+') && !line.startsWith('+++')
  if (isAdded) return ' tasks-diff-line-add'
  const isRemoved = line.startsWith('-') && !line.startsWith('---')
  if (isRemoved) return ' tasks-diff-line-del'
  if (line.startsWith('@@')) return ' tasks-diff-hunk'
  return ''
}

export function renderPatchHtml(raw: string): string {
  let html = ''
  for (const [index, line] of raw.split('\n').entries()) {
    html += `<span class="tasks-diff-code-line${patchLineClass(line)}"><span class="tasks-diff-line-no">${index + 1}</span>${escapeCodeHtml(line)}</span>`
  }
  return html
}

// Two-column (old | new) layout of a patch, drawn with Review's split-diff
// classes so both panels read the same: real line numbers, syntax colours and
// the changed words marked inside each paired line. The rows come from
// `loadSplitRows`, counted in Rust for every client.
export function renderSplitRowsHtml(rows: SplitRow[], filePath: string): string {
  const ext = filePath.split('.').pop() ?? ''
  const cell = (side: 'left' | 'right', kind: string, line: DiffLine | null, html?: string): string => {
    if (!line) return `<div class="review-split-cell review-split-cell--${side} review-split-cell--empty"></div>`
    const lineNo = `<span class="tasks-diff-line-no">${(side === 'left' ? line.oldNo : line.newNo) ?? ''}</span>`
    return `<div class="review-split-cell review-split-cell--${side}${kind}">${lineNo}${html ?? highlightCode(line.text, ext)}</div>`
  }
  let html = ''
  for (const { left, right } of rows) {
    const kind = (left ?? right)?.kind
    // Git's own header isn't code: the file's summary already names it.
    if (!kind || kind === 'header') continue
    if (kind === 'hunk') {
      html += `<div class="review-split-hunk">${escapeCodeHtml(left?.text ?? '')}</div>`
      continue
    }
    if (kind === 'context') {
      html += `<div class="review-split-row">${cell('left', '', left)}${cell('right', '', right)}</div>`
      continue
    }
    const words = left && right ? wordDiff(left.text, right.text) : null
    const before = cell('left', ' review-split-cell--del', left, words?.oldHtml)
    const after = cell('right', ' review-split-cell--add', right, words?.newHtml)
    html += `<div class="review-split-row">${before}${after}</div>`
  }
  return html && `<div class="review-split-diff">${html}</div>`
}

function renderSourceHtml(raw: string): string {
  let html = ''
  for (const [index, line] of raw.split('\n').entries()) {
    const highlighted = escapeCodeHtml(line).replace(
      /\b(const|let|var|function|class|interface|type|export|import|from|return|if|else|for|while|match|pub|fn|struct|impl|async|await|try|catch)\b/g,
      '<span class="tasks-source-keyword">$1</span>',
    )
    html += `<span class="tasks-diff-code-line"><span class="tasks-diff-line-no">${index + 1}</span>${highlighted}</span>`
  }
  return html
}

export function buildCommitFileList(
  files: CommitFile[],
  loadPatch?: (file: string) => Promise<string>,
  loadFullFile?: (file: string) => Promise<string>,
): HTMLElement[] {
  const statusClass: Record<string, string> = { M: 'fl-mod', A: 'fl-add', D: 'fl-del', R: 'fl-ren', C: 'fl-ren', T: 'fl-mod' }
  const entries: HTMLElement[] = []
  for (const file of files) {
    const statusCode = file.status[0] ?? 'M'
    const filePath = file.paths.length > 1 ? file.paths.join(' → ') : file.paths[0] ?? ''
    const targetPath = file.paths.at(-1) ?? filePath
    const entry = document.createElement('div')
    entry.className = 'tasks-commit-file-entry'
    const row = document.createElement(loadPatch ? 'button' : 'div')
    row.className = `tasks-commit-file-row${loadPatch ? ' tasks-commit-file-row--openable' : ''}`
    row.append(
      Object.assign(document.createElement('span'), { className: `tasks-file-status ${statusClass[statusCode] ?? 'fl-mod'}`, textContent: statusCode }),
      Object.assign(document.createElement('span'), { className: 'tasks-file-path', textContent: filePath }),
    )
    entry.appendChild(row)
    if (loadPatch) {
      const patch = document.createElement('pre')
      patch.className = 'tasks-commit-file-diff hidden'
      let loaded = false
      row.title = taskT('changedCode')
      row.addEventListener('click', async () => {
        const opening = patch.classList.contains('hidden')
        patch.classList.toggle('hidden', !opening)
        row.classList.toggle('tasks-commit-file-row--expanded', opening)
        if (!opening || loaded) return
        patch.textContent = taskT('loadingCode')
        try {
          const diff = await loadPatch(targetPath)
          patch.innerHTML = diff.trim() ? renderPatchHtml(diff) : `<span>${taskT('noTextPatch')}</span>`
          loaded = true
        } catch (error) { patch.textContent = String(error) }
      })
      entry.appendChild(patch)
    }
    if (loadFullFile) {
      const fullButton = Object.assign(document.createElement('button'), { className: 'tasks-file-full-btn', textContent: taskT('fullFile'), title: taskT('viewFullCommitFile') })
      const full = document.createElement('pre')
      full.className = 'tasks-commit-file-diff tasks-full-file hidden'
      let loaded = false
      fullButton.addEventListener('click', async () => {
        const opening = full.classList.contains('hidden')
        full.classList.toggle('hidden', !opening)
        if (!opening || loaded) return
        full.textContent = taskT('loadFile')
        try { full.innerHTML = renderSourceHtml(await loadFullFile(targetPath)); loaded = true }
        catch (error) { full.textContent = String(error) }
      })
      entry.append(fullButton, full)
    }
    entries.push(entry)
  }
  return entries
}
