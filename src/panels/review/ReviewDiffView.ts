import { invoke } from '@tauri-apps/api/core'
import { icon } from '../../ui/helpers/icons'
import { reviewT } from './i18n'
import type { ReviewChangeFile, GhComment, FileTypeFilter } from './reviewFormat'
import { filterReviewFiles } from '../../core/review/fileFilter'
import { reviewFileTree, type TreeEntry } from '../../core/review/fileTree'
import type { FilterCounts } from '../../generated/bindings/FilterCounts'
import { buildCommentInputRow } from './ReviewCommentBubble'
import { buildFileDiffRenderers, SPLIT_READY_EVENT } from './reviewFileDiff'

export interface ReviewDiffDom {
  diffView: HTMLElement
  diffSearchInput: HTMLInputElement
  filterBar: HTMLElement
}

export interface ReviewDiffState {
  getLastFiles: () => ReviewChangeFile[]
  getTreeView: () => boolean
  getSplitView: () => boolean
  getExistingComments: () => GhComment[]
  getFileTypeFilter: () => FileTypeFilter
  setFileTypeFilter: (value: FileTypeFilter) => void
  resetFocusedFileIdx: () => void
  getViewedFiles: () => Set<string>
  setFileViewed: (file: string, viewed: boolean) => void
  repoPath: () => string
  getCurrentPrNumber: () => number | null
  getPrIdentifier: () => string
  buildCommentBubble: (c: GhComment) => HTMLElement
  makeLineForm: (filePath: string, line: number, startLine?: number) => HTMLElement
  updateCommentNav: () => void
  showSentLink: (el: HTMLElement, url: string) => void
}

export interface ReviewDiffView {
  renderFiles: () => void
  applyVisibility: () => void
  injectExistingComments: () => void
  updateCommentBadges: () => void
}

// Drag-to-select a line range within a diff container, opening a comment form
// anchored after `getInsertTarget(anchorWrap)` once the drag ends.
function createLineRangeSelector(
  container: HTMLElement,
  filePath: string,
  makeLineForm: ReviewDiffState['makeLineForm'],
  getInsertTarget: (anchorWrap: HTMLElement) => Element,
): { start: (line: number) => void } {
  let dragStart: number | null = null
  const lineFromEl = (el: Element | null): number | null => {
    const wrap = el?.closest<HTMLElement>('[data-line]')
    const n = parseInt(wrap?.dataset.line ?? '', 10)
    return isNaN(n) ? null : n
  }
  const clearHighlight = (): void =>
    container.querySelectorAll('.review-line-wrap--selected').forEach(el => el.classList.remove('review-line-wrap--selected'))
  const highlightRange = (a: number, b: number): void => {
    const lo = Math.min(a, b), hi = Math.max(a, b)
    container.querySelectorAll<HTMLElement>('[data-line]').forEach(wrap => {
      const ln = parseInt(wrap.dataset.line ?? '', 10)
      wrap.classList.toggle('review-line-wrap--selected', ln >= lo && ln <= hi)
    })
  }
  const openRangeForm = (lo: number, hi: number): void => {
    container.querySelectorAll('.review-line-form').forEach(el => el.remove())
    clearHighlight()
    const anchorWrap = container.querySelector<HTMLElement>(`[data-line="${hi}"]`)
    if (!anchorWrap) return
    const form = makeLineForm(filePath, hi, lo < hi ? lo : undefined)
    getInsertTarget(anchorWrap).after(form)
    form.querySelector('textarea')?.focus()
  }
  const onMouseMove = (e: MouseEvent): void => {
    if (dragStart === null) return
    const ln = lineFromEl(document.elementFromPoint(e.clientX, e.clientY))
    if (ln !== null) highlightRange(dragStart, ln)
  }
  const onMouseUp = (e: MouseEvent): void => {
    if (dragStart === null) return
    const ln = lineFromEl(document.elementFromPoint(e.clientX, e.clientY)) ?? dragStart
    const lo = Math.min(dragStart, ln), hi = Math.max(dragStart, ln)
    dragStart = null
    document.removeEventListener('mousemove', onMouseMove)
    document.removeEventListener('mouseup', onMouseUp)
    openRangeForm(lo, hi)
  }
  return {
    start: (line: number) => {
      dragStart = line
      highlightRange(line, line)
      document.addEventListener('mousemove', onMouseMove)
      document.addEventListener('mouseup', onMouseUp)
    },
  }
}

export function buildReviewDiffView(dom: ReviewDiffDom, state: ReviewDiffState): ReviewDiffView {
  const { diffView, diffSearchInput, filterBar } = dom

  // ── Diff renderer ─────────────────────────────────────────────────────────
  const { buildFileDiff, buildFileDiffSideBySide } = buildFileDiffRenderers({
    makeLineForm: state.makeLineForm,
    createLineRangeSelector: (container: HTMLElement, filePath: string, getInsertTarget: (anchorWrap: HTMLElement) => Element) =>
      createLineRangeSelector(container, filePath, state.makeLineForm, getInsertTarget),
  })

  const makeFileDetails = (f: ReviewChangeFile): HTMLDetailsElement => {
    const viewedSet = state.getViewedFiles()
    const details = document.createElement('details')
    details.className = 'review-file-detail'
    details.dataset.filestate = f.state
    details.dataset.filename = f.file
    details.open = state.getLastFiles().length <= 5
    details.classList.toggle('review-file-viewed', viewedSet.has(f.file))

    const viewedCb = document.createElement('input')
    viewedCb.type = 'checkbox'; viewedCb.className = 'review-viewed-cb'
    viewedCb.checked = viewedSet.has(f.file); viewedCb.title = reviewT('viewed')
    viewedCb.addEventListener('click', e => e.stopPropagation())
    viewedCb.addEventListener('change', e => {
      e.stopPropagation()
      state.setFileViewed(f.file, viewedCb.checked)
      details.classList.toggle('review-file-viewed', viewedCb.checked)
      if (viewedCb.checked) details.open = false
    })

    const stateTag = Object.assign(document.createElement('span'), {
      className: `review-file-state review-file-state--${f.state.toLowerCase()}`, textContent: f.state,
    })
    const nameEl = Object.assign(document.createElement('span'), {
      className: 'review-file-name', textContent: f.file, title: reviewT('copyPath'),
    })
    nameEl.addEventListener('click', e => {
      e.stopPropagation()
      navigator.clipboard.writeText(f.file).then(() => {
        nameEl.textContent = reviewT('copied')
        setTimeout(() => { nameEl.textContent = f.file }, 1500)
      }).catch(() => {})
    })
    const editorBtn = Object.assign(document.createElement('button'), {
      className: 'review-editor-btn review-icon-btn', title: reviewT('openInEditor'), innerHTML: icon('edit'),
    })
    editorBtn.addEventListener('click', e => {
      e.stopPropagation()
      invoke('open_in_editor', { path: `${state.repoPath()}/${f.file}` }).catch(() => {})
    })
    const statsEl = document.createElement('span')
    statsEl.className = 'review-file-stats'
    statsEl.append(
      Object.assign(document.createElement('span'), { className: 'review-stat-add', textContent: `+${f.additions}` }),
      Object.assign(document.createElement('span'), { className: 'review-stat-del', textContent: `-${f.deletions}` }),
    )

    const fileCommentCount = state.getExistingComments().filter(c => c.path === f.file).length
    const commentBadge = Object.assign(document.createElement('span'), {
      className: `review-comment-badge${fileCommentCount === 0 ? ' hidden' : ''}`,
      textContent: fileCommentCount > 0 ? `💬 ${fileCommentCount}` : '',
      title: reviewT('commentCount', { count: fileCommentCount }),
    })
    commentBadge.addEventListener('click', e => {
      e.stopPropagation()
      details.open = true
      requestAnimationFrame(() => {
        const first = details.querySelector<HTMLElement>('.review-existing-comment')
        first?.scrollIntoView({ behavior: 'smooth', block: 'center' })
      })
    })

    const fileCommentBtn = Object.assign(document.createElement('button'), {
      className: 'review-file-comment-btn', title: reviewT('fileComment'), textContent: '💬',
    })
    fileCommentBtn.addEventListener('click', e => {
      e.stopPropagation()
      if (details.querySelector('.review-file-comment-form')) return
      const form = document.createElement('div')
      form.className = 'review-file-comment-form'
      const { textarea: ta, actionsRow: acts, sendBtn, cancelBtn, status: st } =
        buildCommentInputRow({ rows: 2, placeholder: reviewT('commentPlaceholder'), sendLabel: reviewT('sendComment'), withStatus: true })
      form.append(ta, acts)
      cancelBtn.addEventListener('click', () => form.remove())
      sendBtn.addEventListener('click', async () => {
        const body = ta.value.trim()
        if (!body || state.getCurrentPrNumber() === null) return
        sendBtn.disabled = true
        try {
          const url = await invoke<string>('gh_pr_comment', { path: state.repoPath(), branch: state.getPrIdentifier(), body: `**${f.file}**\n\n${body}` })
          ta.value = ''; state.showSentLink(st, url)
          setTimeout(() => form.remove(), 4000)
        } catch (err) {
          st.textContent = String(err); st.className = 'review-comment-status review-comment-err'
        } finally { sendBtn.disabled = false }
      })
      sum.after(form); ta.focus()
    })

    const sum = document.createElement('summary')
    sum.className = 'review-file-summary'
    sum.append(viewedCb, stateTag, nameEl, commentBadge, editorBtn, fileCommentBtn, statsEl)
    // El cuerpo se arma la primera vez que se abre el fichero, no al pintar la
    // lista. Con sesenta y seis ficheros —que se pintan todos cerrados— eran
    // decenas de miles de nodos que nadie llega a ver, y la rama tardaba un
    // segundo en abrirse.
    const buildBody = (): void => {
      details.append(state.getSplitView() ? buildFileDiffSideBySide(f.chunk, f.file) : buildFileDiff(f.chunk, f.file))
    }
    details.append(sum)
    // Los que llevan comentarios se arman aunque estén cerrados: ir al
    // comentario siguiente los busca en el DOM, y si no están, los comentarios
    // de un PR desaparecen del panel.
    if (details.open || fileCommentCount > 0) buildBody()
    const ensureBody = (): void => {
      // Una vez: al cerrar se queda armado, que reabrirlo es lo normal y
      // rehacerlo perdería los comentarios a medio escribir.
      if (details.childElementCount === 1) buildBody()
    }
    details.addEventListener('toggle', () => { if (details.open) ensureBody() })
    // Los comentarios del PR llegan por su cuenta, después de pintar la lista:
    // sin cuerpo no hay dónde ponerlos y no se ven en ninguna parte.
    details.addEventListener('bento:ensure-body', ensureBody)
    return details
  }

  // ── Render files (flat or tree) ───────────────────────────────────────────
  // The files are built at once, flat, so whoever renders can reach them right
  // away; the tree comes from the core (`bento_review::file_tree`) and only
  // reorders those same nodes under their folder headings. Without an answer
  // the list stays flat; an answer to an older render is dropped.
  let treeTurn = 0
  const arrangeTree = async (files: ReviewChangeFile[], nodes: HTMLElement[]): Promise<void> => {
    const turn = ++treeTurn
    const tree = await reviewFileTree(files.map(f => f.file)).catch(() => null)
    const isStale = turn !== treeTurn || !Array.isArray(tree)
    if (isStale) return
    const arranged: HTMLElement[] = []
    for (const entry of tree) {
      const node = treeNode(entry, nodes)
      if (node) arranged.push(node)
    }
    diffView.replaceChildren(...arranged)
  }

  // The node one tree entry stands for: a folder heading, or the file's own
  // details (none if the core named an index this render doesn't have).
  const treeNode = (entry: TreeEntry, nodes: HTMLElement[]): HTMLElement | undefined => {
    if (entry.kind === 'dir') {
      return Object.assign(document.createElement('div'), { className: 'review-tree-dir-name', textContent: entry.name + '/' })
    }
    return nodes[entry.index]
  }

  const renderFiles = (): void => {
    state.resetFocusedFileIdx()
    const lastFiles = state.getLastFiles()
    const nodes = lastFiles.map(f => makeFileDetails(f))
    diffView.replaceChildren(...nodes)
    if (state.getTreeView()) void arrangeTree(lastFiles, nodes)
    else treeTurn++
    applyVisibility()
    renderFilterBar()
  }

  // ── Search + filter visibility ────────────────────────────────────────────
  // Which files a filter shows, how many each has and whether "commented" is
  // offered are the core's (`bento_review::file_filter`), the rule the CLI and
  // the phone filter by; the search by name and the painting stay here. One
  // answer paints both the files and the bar; an older one arriving late is
  // dropped.
  let filterTurn = 0
  const refreshFilters = async (): Promise<void> => {
    const turn = ++filterTurn
    const lastFiles = state.getLastFiles()
    const commentedPaths = new Set(state.getExistingComments().map(c => c.path))
    const files = lastFiles.map(f => ({ status: f.state, commented: commentedPaths.has(f.file) }))
    const result = await filterReviewFiles(files, state.getFileTypeFilter()).catch(() => null)
    // A failed or malformed answer leaves the files as they are shown.
    if (turn !== filterTurn || !Array.isArray(result?.shown)) return
    if (result.filter !== state.getFileTypeFilter()) state.setFileTypeFilter(result.filter)
    paintVisibility(new Set(result.shown.map(index => lastFiles[index]?.file)))
    paintFilterBar(result.counts)
  }
  const applyVisibility = (): void => { void refreshFilters() }

  const paintVisibility = (shown: Set<string | undefined>): void => {
    const q = diffSearchInput.value.toLowerCase()
    diffView.querySelectorAll<HTMLElement>('.review-file-detail').forEach(el => {
      const filename = el.dataset.filename ?? ''
      const failsFilter = !shown.has(filename)
      const failsSearch = q !== '' && !filename.toLowerCase().includes(q)
      el.classList.toggle('hidden', failsFilter || failsSearch)
    })
  }

  diffSearchInput.addEventListener('input', applyVisibility)

  // ── Filter bar ────────────────────────────────────────────────────────────
  const renderFilterBar = applyVisibility
  const paintFilterBar = (counts: FilterCounts): void => {
    if (counts.all === 0) { filterBar.classList.add('hidden'); return }
    filterBar.classList.remove('hidden')
    const mkBtn = (label: string, value: FileTypeFilter): HTMLButtonElement => {
      const btn = Object.assign(document.createElement('button'), {
        className: `review-filter-btn${state.getFileTypeFilter() === value ? ' review-filter-btn--active' : ''}`, textContent: label,
      })
      btn.addEventListener('click', () => {
        state.setFileTypeFilter(value)
        filterBar.querySelectorAll('.review-filter-btn').forEach(b => b.classList.remove('review-filter-btn--active'))
        btn.classList.add('review-filter-btn--active')
        applyVisibility()
      })
      return btn
    }
    const filterBtns: HTMLButtonElement[] = [
      mkBtn(`All ${counts.all}`, 'all'),
      mkBtn(`+${counts.added} Added`, 'A'),
      mkBtn(`~${counts.modified} Modified`, 'M'),
      mkBtn(`−${counts.deleted} Deleted`, 'D'),
    ]
    if (counts.commented > 0) filterBtns.push(mkBtn(`💬 ${counts.commented}`, 'commented'))
    filterBar.replaceChildren(...filterBtns)
  }

  // ── Update comment badges on file headers ────────────────────────────────
  const updateCommentBadges = (): void => {
    diffView.querySelectorAll<HTMLElement>('.review-file-detail').forEach(el => {
      const filename = el.dataset.filename ?? ''
      const count = state.getExistingComments().filter(c => c.path === filename).length
      const badge = el.querySelector<HTMLElement>('.review-comment-badge')
      if (!badge) return
      if (count > 0) {
        badge.textContent = `💬 ${count}`
        badge.title = reviewT('commentCount', { count })
        badge.classList.remove('hidden')
      } else {
        badge.classList.add('hidden')
      }
    })
    renderFilterBar()
  }

  // ── Inject existing PR comments ───────────────────────────────────────────
  const injectExistingComments = (): void => {
    diffView.querySelectorAll('.review-existing-comment').forEach(el => el.remove())
    diffView.querySelectorAll('.review-comment-orphans').forEach(el => el.remove())
    // Armar los ficheros que tengan comentarios: llegan después de pintar la
    // lista, cuando la mayoría está sin armar, y sin cuerpo no hay dónde
    // ponerlos.
    const commented = new Set(state.getExistingComments().map(c => c.path))
    for (const detail of diffView.querySelectorAll<HTMLElement>('.review-file-detail')) {
      if (commented.has(detail.dataset.filename ?? '')) {
        detail.dispatchEvent(new Event('bento:ensure-body'))
      }
    }
    const fileContainers = [...diffView.querySelectorAll<HTMLElement>('[data-filepath]')]
    const orphans = new Map<HTMLElement, GhComment[]>()

    for (const c of state.getExistingComments()) {
      const fileContainer = fileContainers.find(el => el.dataset.filepath === c.path)
      if (!fileContainer) continue
      const lineWrap = fileContainer.querySelector<HTMLElement>(`[data-line="${c.line}"]`)
      if (lineWrap) {
        // Line is visible in the diff — inject inline
        const insertAnchor = lineWrap.closest('.review-split-row') ?? lineWrap
        insertAnchor.after(state.buildCommentBubble(c))
      } else {
        // Line not in diff context — collect as orphan to show at file bottom
        const list = orphans.get(fileContainer) ?? []
        list.push(c)
        orphans.set(fileContainer, list)
      }
    }

    // Append orphan comments at the bottom of their file diff
    for (const [container, comments] of orphans) {
      const section = document.createElement('div')
      section.className = 'review-comment-orphans'
      for (const c of comments) {
        const bubble = state.buildCommentBubble(c)
        const lineNote = Object.assign(document.createElement('div'), {
          className: 'review-orphan-line-note',
          textContent: reviewT('lineRange', { line: c.line ?? '', file: c.path.split('/').pop() ?? '' }),
        })
        bubble.prepend(lineNote)
        section.append(bubble)
      }
      container.append(section)
    }

    updateCommentBadges()
    state.updateCommentNav()
  }

  // A side-by-side body gets its rows after it was built; until then its lines
  // aren't there and its comments would land as orphans. Place them again.
  diffView.addEventListener(SPLIT_READY_EVENT, () => injectExistingComments())

  return { renderFiles, applyVisibility, injectExistingComments, updateCommentBadges }
}
