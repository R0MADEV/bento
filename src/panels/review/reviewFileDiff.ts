import { reviewT } from './i18n'
import { esc, highlightCode, wordDiff } from './reviewFormat'
import { loadDiffLines, loadSplitRows, type DiffLine, type SplitRow } from '../../core/git/splitDiff'

// Pintar el diff de un archivo, en línea o a dos columnas. Lo que cambia entre
// los dos modos es solo cómo se colocan las líneas: el resto (anclas para
// comentar, selección por rango) es igual, y por eso reciben los mismos
// ganchos desde el panel.

// Fired (bubbling) once a body has its lines, which come from the backend
// after the body is already in the DOM.
export const DIFF_READY_EVENT = 'bento:diff-ready'

// The lines are counted in Rust (`bento_review::diff_lines`), shared with the
// CLI and the phone page, so they land after the body is in the DOM: whoever
// places comments on them waits for DIFF_READY_EVENT. Without them the body
// shows the raw patch, which has no line to comment on rather than a wrong one.
function whenLinesArrive<T>(container: HTMLElement, chunk: string, lines: Promise<T>, fill: (lines: T) => void): void {
  void lines
    .then(fill)
    .catch(() => {
      const raw = document.createElement('pre')
      raw.className = 'review-diff-raw'
      raw.textContent = chunk
      container.replaceChildren(raw)
    })
    .finally(() => container.dispatchEvent(new Event(DIFF_READY_EVENT, { bubbles: true })))
}

export interface FileDiffDeps {
  makeLineForm: (filePath: string, line: number, startLine?: number) => HTMLElement
  createLineRangeSelector: (container: HTMLElement, filePath: string, getInsertTarget: (anchorWrap: HTMLElement) => Element) => { start: (line: number) => void }
}

export function buildFileDiffRenderers(deps: FileDiffDeps): {
  buildFileDiff: (chunk: string, filePath: string) => HTMLElement
  buildFileDiffSideBySide: (chunk: string, filePath: string) => HTMLElement
} {
  const { createLineRangeSelector } = deps
  const buildFileDiff = (chunk: string, filePath: string): HTMLElement => {
    const container = document.createElement('div')
    container.dataset.filepath = filePath
    const ext = filePath.split('.').pop() ?? ''
    const rangeSelector = createLineRangeSelector(container, filePath, anchorWrap => anchorWrap)

    // El HTML de todas las líneas se junta y se asigna de una vez al final:
    // cada línea hacía su propio `innerHTML`, o sea dos mil parseos de HTML
    // para abrir un fichero, y el tirón se nota al desplegarlo.
    const html: string[] = []
    const mkWrap = (lineNo: number | null, prefix: string, codeHtml: string, extraCls: string): void => {
      const line = lineNo === null ? '' : ` data-line="${lineNo}"`
      const button = lineNo === null
        ? ''
        : `<button class="review-line-comment-btn" title="${esc(reviewT('commentLine', { line: lineNo }))}">+</button>`
      html.push(
        `<div class="review-diff-line-wrap"${line}>`
        + `<div class="tasks-diff-code-line${extraCls ? ' ' + extraCls : ''}">${button}`
        + `<span><span class="tasks-diff-line-no">${lineNo ?? ''}</span>${esc(prefix)}${codeHtml}</span>`
        + '</div></div>',
      )
    }

    // A change block: what was removed, then what replaced it, paired line by
    // line for the word diff.
    const paintChange = (removed: DiffLine[], added: DiffLine[]): void => {
      for (let j = 0; j < removed.length; j++) {
        const pair = added[j]
        const lineHtml = pair ? wordDiff(removed[j].text, pair.text).oldHtml : highlightCode(removed[j].text, ext)
        mkWrap(null, '-', lineHtml, 'tasks-diff-line-del')
      }
      for (let j = 0; j < added.length; j++) {
        const pair = removed[j]
        const lineHtml = pair ? wordDiff(pair.text, added[j].text).newHtml : highlightCode(added[j].text, ext)
        mkWrap(added[j].newNo, '+', lineHtml, 'tasks-diff-line-add')
      }
    }

    const fill = (lines: DiffLine[]): void => {
      let removed: DiffLine[] = []
      let added: DiffLine[] = []
      const flush = (): void => {
        paintChange(removed, added)
        removed = []
        added = []
      }
      for (const line of lines) {
        if (line.kind === 'removed') {
          // A removal after additions starts a new change block.
          if (added.length > 0) flush()
          removed.push(line)
          continue
        }
        if (line.kind === 'added') { added.push(line); continue }
        flush()
        // Git's own header isn't code: the file's summary already names it.
        if (line.kind === 'header') continue
        if (line.kind === 'hunk') {
          html.push(
            '<div class="review-diff-line-wrap"><div class="tasks-diff-code-line tasks-diff-hunk">'
            + `<span><span class="tasks-diff-line-no"></span>${esc(line.text)}</span></div></div>`,
          )
          continue
        }
        mkWrap(line.newNo, ' ', highlightCode(line.text, ext), '')
      }
      flush()
      container.innerHTML = html.join('')
    }

    // El botón de comentar, por delegación: dos mil escuchas era una por
    // línea, y con el bloque armado de golpe ya no hay dónde colgarlas.
    container.addEventListener('mousedown', event => {
      const target = event.target as HTMLElement
      if (!target.classList.contains('review-line-comment-btn')) return
      const line = Number(target.closest<HTMLElement>('[data-line]')?.dataset.line)
      if (!Number.isFinite(line)) return
      event.preventDefault()
      rangeSelector.start(line)
    })
    whenLinesArrive(container, chunk, loadDiffLines(chunk), fill)
    return container
  }

  // ── Side-by-side diff renderer ────────────────────────────────────────────

  const buildFileDiffSideBySide = (chunk: string, filePath: string): HTMLElement => {
    const container = document.createElement('div')
    container.className = 'review-split-diff'
    container.dataset.filepath = filePath
    const ext = filePath.split('.').pop() ?? ''

    // Drag-to-select (right side only)
    const rangeSelector = createLineRangeSelector(
      container, filePath,
      (anchorWrap: HTMLElement) => anchorWrap.closest('.review-split-row') ?? anchorWrap,
    )

    const mkRightCell = (lineNo: number, text: string, extraCls: string, preHtml?: string): HTMLElement => {
      const cell = document.createElement('div')
      cell.className = `review-split-cell review-split-cell--right ${extraCls}`
      cell.dataset.line = String(lineNo)
      const addBtn = Object.assign(document.createElement('button'), {
        className: 'review-line-comment-btn', textContent: '+', title: reviewT('commentLine', { line: lineNo }),
      })
      const cap = lineNo
      addBtn.addEventListener('mousedown', e => {
        e.preventDefault(); rangeSelector.start(cap)
      })
      cell.innerHTML = `<span class="tasks-diff-line-no">${lineNo}</span>${preHtml ?? highlightCode(text, ext)}`
      cell.prepend(addBtn)
      return cell
    }

    const fill = (rows: SplitRow[]): void => {
      for (const { left: before, right: after } of rows) {
        const kind = (before ?? after)?.kind
        // Git's own header isn't code: the file's summary already names it.
        if (!kind || kind === 'header') continue
        if (kind === 'hunk') {
          container.append(Object.assign(document.createElement('div'), { className: 'review-split-hunk', textContent: before?.text ?? '' }))
          continue
        }
        const line = document.createElement('div')
        line.className = 'review-split-row'
        const left = document.createElement('div')
        if (kind === 'context' && before && after) {
          left.className = 'review-split-cell review-split-cell--left'
          left.innerHTML = `<span class="tasks-diff-line-no">${before.oldNo ?? ''}</span>${highlightCode(before.text, ext)}`
          line.append(left, mkRightCell(after.newNo ?? 0, after.text, ''))
          container.append(line)
          continue
        }
        const wdiff = (before && after) ? wordDiff(before.text, after.text) : null
        if (before) {
          left.className = 'review-split-cell review-split-cell--left review-split-cell--del'
          left.innerHTML = `<span class="tasks-diff-line-no">${before.oldNo ?? ''}</span>${wdiff ? wdiff.oldHtml : highlightCode(before.text, ext)}`
        } else {
          left.className = 'review-split-cell review-split-cell--left review-split-cell--empty'
        }
        const right = after
          ? mkRightCell(after.newNo ?? 0, after.text, 'review-split-cell--add', wdiff?.newHtml)
          : Object.assign(document.createElement('div'), { className: 'review-split-cell review-split-cell--right review-split-cell--empty' })
        line.append(left, right)
        container.append(line)
      }
    }

    whenLinesArrive(container, chunk, loadSplitRows(chunk), fill)
    return container
  }

  // ── Build a file <details> element ────────────────────────────────────────

  return { buildFileDiff, buildFileDiffSideBySide }
}
