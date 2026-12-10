// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (..._args: unknown[]) => undefined as unknown),
}))

// The core's answer to `review_file_filter` (`bento_review::file_filter`),
// what the Tauri command returns for these files.
function coreFileFilter(args: { files: Array<{ status: string; commented: boolean; path?: string }>; filter: string; search?: string }) {
  const kind = (status: string) => {
    if (status.startsWith('A')) return 'A'
    if (status.startsWith('D')) return 'D'
    return 'M'
  }
  const passes = (filter: string, f: { status: string; commented: boolean }) =>
    filter === 'all' || (filter === 'commented' ? f.commented : kind(f.status) === filter)
  const needle = (args.search ?? '').trim().toLowerCase()
  const found = args.files.flatMap((f, index) => (f.path ?? '').toLowerCase().includes(needle) ? [index] : [])
  const count = (filter: string) => found.filter(index => passes(filter, args.files[index])).length
  const counts = { all: found.length, added: count('A'), modified: count('M'), deleted: count('D'), commented: count('commented') }
  const filter = args.filter === 'commented' && counts.commented === 0 ? 'all' : args.filter
  const shown = found.filter(index => passes(filter, args.files[index]))
  return { shown, counts, filter }
}

// The core's answer to `git_diff_lines` (`bento_review::diff_lines`) for the
// plain patches these tests draw: no `\` notes, one file each.
function coreDiffLines(args: { patch: string }) {
  const lines: Array<{ kind: string; file: string; oldNo: number | null; newNo: number | null; text: string }> = []
  let oldNo = 0
  let newNo = 0
  let inHunk = false
  for (const raw of args.patch.split('\n')) {
    const hunk = raw.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/)
    if (hunk) {
      oldNo = Number(hunk[1]); newNo = Number(hunk[2]); inHunk = true
      lines.push({ kind: 'hunk', file: '', oldNo: null, newNo: null, text: raw })
      continue
    }
    if (!inHunk) { lines.push({ kind: 'header', file: '', oldNo: null, newNo: null, text: raw }); continue }
    if (raw.startsWith('-')) { lines.push({ kind: 'removed', file: '', oldNo: oldNo++, newNo: null, text: raw.slice(1) }); continue }
    if (raw.startsWith('+')) { lines.push({ kind: 'added', file: '', oldNo: null, newNo: newNo++, text: raw.slice(1) }); continue }
    if (raw.startsWith(' ')) lines.push({ kind: 'context', file: '', oldNo: oldNo++, newNo: newNo++, text: raw.slice(1) })
  }
  return lines
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { buildReviewDiffView, type ReviewDiffState } from '../../../src/panels/review/ReviewDiffView'
import type { ReviewChangeFile, GhComment } from '../../../src/panels/review/reviewFormat'

function setup() {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'en')
  mocks.invoke.mockReset()
  mocks.invoke.mockImplementation(async (...args: unknown[]) => {
    const [command, payload] = args as [string, unknown]
    if (command === 'review_file_tree') { if (treeDown) throw new Error('down'); return TREE_ANSWER }
    if (command === 'git_diff_lines') return coreDiffLines(payload as { patch: string })
    return command === 'review_file_filter' ? coreFileFilter(payload as Parameters<typeof coreFileFilter>[0]) : ''
  })
}

// The core's answer to `review_file_tree` (`bento_review::file_tree`) for
// ['src/nested/a.ts', 'root.ts']: the root file first, then the folder.
const TREE_ANSWER = [{ kind: 'file', index: 1 }, { kind: 'dir', name: 'src/nested' }, { kind: 'file', index: 0 }]
let treeDown = false

const settle = (): Promise<void> => new Promise(resolve => setTimeout(resolve, 0))

function makeDom() {
  return {
    diffView: document.createElement('div'),
    diffSearchInput: Object.assign(document.createElement('input'), { type: 'search' }) as HTMLInputElement,
    filterBar: document.createElement('div'),
  }
}

const UNIFIED_CHUNK = [
  'diff --git a/src/a.ts b/src/a.ts',
  '--- a/src/a.ts',
  '+++ b/src/a.ts',
  '@@ -1,2 +1,2 @@',
  '-old line',
  '+new line',
  ' context line',
].join('\n')

function makeFile(over: Partial<ReviewChangeFile> = {}): ReviewChangeFile {
  return { file: 'src/a.ts', additions: 1, deletions: 1, chunk: UNIFIED_CHUNK, state: 'M', ...over } as ReviewChangeFile
}

interface Harness {
  dom: ReturnType<typeof makeDom>
  state: ReviewDiffState
  data: {
    lastFiles: ReviewChangeFile[]
    treeView: boolean
    splitView: boolean
    existingComments: GhComment[]
    fileTypeFilter: import('../../../src/panels/review/reviewFormat').FileTypeFilter
    viewedFiles: Set<string>
    repoPath: string
    currentPrNumber: number | null
  }
  setFileViewed: ReturnType<typeof vi.fn>
  buildCommentBubble: ReturnType<typeof vi.fn>
  makeLineForm: ReturnType<typeof vi.fn>
  updateCommentNav: ReturnType<typeof vi.fn>
  showSentLink: ReturnType<typeof vi.fn>
}

function makeHarness(overrides: Partial<Harness['data']> = {}): Harness {
  const dom = makeDom()
  const data: Harness['data'] = {
    lastFiles: [makeFile()],
    treeView: false,
    splitView: false,
    existingComments: [],
    fileTypeFilter: 'all',
    viewedFiles: new Set(),
    repoPath: '/repo',
    currentPrNumber: 42,
    ...overrides,
  }
  const setFileViewed = vi.fn((file: string, viewed: boolean) => {
    if (viewed) data.viewedFiles.add(file); else data.viewedFiles.delete(file)
  })
  const buildCommentBubble = vi.fn((c: GhComment) => {
    const el = document.createElement('div')
    el.className = 'review-existing-comment'
    el.dataset.commentId = String(c.id)
    return el
  })
  const makeLineForm = vi.fn(() => document.createElement('div'))
  const updateCommentNav = vi.fn()
  const showSentLink = vi.fn()
  const state: ReviewDiffState = {
    getLastFiles: () => data.lastFiles,
    getTreeView: () => data.treeView,
    getSplitView: () => data.splitView,
    getExistingComments: () => data.existingComments,
    getFileTypeFilter: () => data.fileTypeFilter,
    setFileTypeFilter: value => { data.fileTypeFilter = value },
    resetFocusedFileIdx: vi.fn(),
    getViewedFiles: () => data.viewedFiles,
    setFileViewed,
    repoPath: () => data.repoPath,
    getCurrentPrNumber: () => data.currentPrNumber,
    getPrIdentifier: () => (data.currentPrNumber !== null ? String(data.currentPrNumber) : 'branch'),
    buildCommentBubble,
    makeLineForm,
    updateCommentNav,
    showSentLink,
  }
  return { dom, state, data, setFileViewed, buildCommentBubble, makeLineForm, updateCommentNav, showSentLink }
}

describe('renderFiles', () => {
  it('renders one file-detail per file with correct state/filename dataset', () => {
    setup()
    const h = makeHarness({ lastFiles: [makeFile({ file: 'src/a.ts', state: 'M' }), makeFile({ file: 'src/b.ts', state: 'A' })] })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    const details = h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')
    expect(details).toHaveLength(2)
    expect(details[0].dataset.filename).toBe('src/a.ts')
    expect(details[0].dataset.filestate).toBe('M')
    expect(details[1].dataset.filestate).toBe('A')
  })

  it('groups files by directory in tree view with a dir-name header', async () => {
    setup()
    const h = makeHarness({
      treeView: true,
      lastFiles: [makeFile({ file: 'src/nested/a.ts' }), makeFile({ file: 'root.ts' })],
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await settle()
    expect(mocks.invoke).toHaveBeenCalledWith('review_file_tree', { paths: ['src/nested/a.ts', 'root.ts'] })
    const order = [...h.dom.diffView.children].map(el => el.classList.contains('review-tree-dir-name')
      ? el.textContent
      : (el as HTMLElement).dataset.filename)
    expect(order).toEqual(['root.ts', 'src/nested/', 'src/nested/a.ts'])
  })

  it('keeps the files, flat, when the core does not answer the tree', async () => {
    setup()
    treeDown = true
    const h = makeHarness({
      treeView: true,
      lastFiles: [makeFile({ file: 'src/nested/a.ts' }), makeFile({ file: 'root.ts' })],
    })
    buildReviewDiffView(h.dom, h.state).renderFiles()
    await settle()
    expect(h.dom.diffView.querySelectorAll('.review-tree-dir-name')).toHaveLength(0)
    expect(h.dom.diffView.querySelectorAll('.review-file-detail')).toHaveLength(2)
    treeDown = false
  })

  it('does not build the diff of a file nobody has opened', () => {
    // With sixty-six files they are all drawn closed, and still the body of
    // each one was built: tens of thousands of nodes nobody sees, and the
    // branch took a second to open.
    setup()
    const many = Array.from({ length: 40 }, (_, n) => makeFile({ file: `src/f${n}.ts` }))
    const h = makeHarness({ lastFiles: many })
    const view = buildReviewDiffView(h.dom, h.state)

    view.renderFiles()

    expect(h.dom.diffView.querySelectorAll('.review-file-detail')).toHaveLength(40)
    expect(h.dom.diffView.querySelectorAll('.tasks-diff-line-add')).toHaveLength(0)
  })

  it('builds it the first time the file is opened, and only once', async () => {
    setup()
    const h = makeHarness({ lastFiles: Array.from({ length: 40 }, (_, n) => makeFile({ file: `src/f${n}.ts` })) })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    const details = h.dom.diffView.querySelector<HTMLDetailsElement>('.review-file-detail')!

    details.open = true
    details.dispatchEvent(new Event('toggle'))
    await settle()
    const first = details.querySelectorAll('.tasks-diff-line-add').length

    details.open = false
    details.dispatchEvent(new Event('toggle'))
    details.open = true
    details.dispatchEvent(new Event('toggle'))

    expect(first).toBeGreaterThan(0)
    expect(details.querySelectorAll('.tasks-diff-line-add')).toHaveLength(first)
  })

  it('does build the ones that carry comments, closed or not', async () => {
    // Jumping to the next comment looks them up in the DOM: without building
    // their file, a PR's comments would vanish from the panel.
    setup()
    // More than five, which is when the panel draws them closed.
    const files = Array.from({ length: 8 }, (_, n) => makeFile({ file: `src/f${n}.ts` }))
    const h = makeHarness({
      lastFiles: files,
      existingComments: [{ id: 1, path: 'src/f7.ts', line: 1, body: 'esto', user: { login: 'x' } } as unknown as GhComment],
    })
    const view = buildReviewDiffView(h.dom, h.state)

    view.renderFiles()
    await settle()

    const details = [...h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')]
    const [a, b] = [details[0], details[7]]
    expect(a.querySelectorAll('.tasks-diff-line-add')).toHaveLength(0)
    expect(b.querySelectorAll('.tasks-diff-line-add').length).toBeGreaterThan(0)
  })

  it('keeps the indentation of the code it shows', async () => {
    // Without declaring it, the browser collapses consecutive spaces and the
    // code ends up flush against the margin: a diff like that is unreadable.
    setup()
    const chunk = ['diff --git a/x.rs b/x.rs', '--- a/x.rs', '+++ b/x.rs', '@@ -1,1 +1,2 @@',
      '+    if !ok { return; }'].join('\n')
    const h = makeHarness({ lastFiles: [makeFile({ file: 'x.rs', chunk })] })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await settle()

    const line = [...h.dom.diffView.querySelectorAll('.tasks-diff-code-line')]
      .find(el => el.textContent?.includes('if !ok'))!
    expect(line.textContent).toContain('    if !ok')
  })

  it('declares the whitespace rule that keeps that indentation on screen', () => {
    // The text reaches the DOM fine, but unless the browser is told, it collapses
    // consecutive spaces and the code looks flush against the margin. It is CSS,
    // so it can only be checked in the stylesheet.
    const css = readFileSync(resolve(__dirname, '../../../src/styles.css'), 'utf8')
    const rule = css.split('\n').find(l => l.startsWith('.tasks-diff-code-line '))

    expect(rule).toMatch(/white-space:\s*pre/)
  })

  it('leaves the off-screen files and lines for the browser to skip', () => {
    // With sixteen hundred files that is twenty thousand nodes, and each open
    // file of a thousand lines adds another seven thousand. `content-visibility`
    // tells the browser not to lay out or paint what is outside the viewport,
    // and `contain-intrinsic-size` gives it the height it would have so the
    // scrollbar does not jump.
    const css = readFileSync(resolve(__dirname, '../../../src/styles.css'), 'utf8')
    const rules = css.split('\n')
    const detail = rules.find(l => l.startsWith('.review-file-detail {'))
    const line = rules.find(l => l.startsWith('.review-diff-line-wrap {'))

    expect(detail).toMatch(/content-visibility:\s*auto/)
    expect(detail).toMatch(/contain-intrinsic-size/)
    expect(line).toMatch(/content-visibility:\s*auto/)
    expect(line).toMatch(/contain-intrinsic-size/)
  })

  it('shows comments that arrive after the list was drawn', () => {
    // A file's body is built when it is opened, and the PR comments arrive on
    // their own, later: if the file is not built there is nowhere to put them
    // and the comment shows up nowhere.
    setup()
    const files = Array.from({ length: 8 }, (_, n) => makeFile({ file: `src/f${n}.ts` }))
    const h = makeHarness({ lastFiles: files })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()

    // Now they arrive, as when GitHub answers.
    h.data.existingComments = [
      { id: 1, path: 'src/f7.ts', line: 1, body: 'esto sobra', user: { login: 'x' } } as unknown as GhComment,
    ]
    view.injectExistingComments()

    expect(h.dom.diffView.querySelectorAll('.review-existing-comment')).toHaveLength(1)
  })

  it('renders unified diff lines with correct add/del markup and line numbers', async () => {
    setup()
    const h = makeHarness()
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await settle()
    const detail = h.dom.diffView.querySelector('.review-file-detail')!
    const addWrap = detail.querySelector('.tasks-diff-line-add')!.closest('[data-line]') as HTMLElement
    expect(addWrap.dataset.line).toBe('1')
    expect(detail.querySelector('.tasks-diff-line-del')).toBeTruthy()
  })

  // What `git_diff_split_rows` answers for UNIFIED_CHUNK (`bento_review::diff_lines`).
  const splitRowsOfUnifiedChunk = (): unknown[] => {
    const line = (kind: string, oldNo: number | null, newNo: number | null, text: string) => ({ kind, file: 'src/a.ts', oldNo, newNo, text })
    const same = (l: ReturnType<typeof line>) => ({ left: l, right: l })
    return [
      same(line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts')),
      same(line('header', null, null, '--- a/src/a.ts')),
      same(line('header', null, null, '+++ b/src/a.ts')),
      same(line('hunk', null, null, '@@ -1,2 +1,2 @@')),
      { left: line('removed', 1, null, 'old line'), right: line('added', null, 1, 'new line') },
      same(line('context', 2, 2, 'context line')),
    ]
  }
  const flush = (): Promise<void> => new Promise(resolve => setTimeout(resolve, 0))

  it('renders split view as left/right rows when splitView is enabled', async () => {
    setup()
    mocks.invoke.mockResolvedValue(splitRowsOfUnifiedChunk())
    const h = makeHarness({ splitView: true })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await flush()
    const detail = h.dom.diffView.querySelector('.review-file-detail')!
    expect(detail.querySelector('.review-split-diff')).toBeTruthy()
    expect(detail.querySelectorAll('.review-split-row')).toHaveLength(2)
  })

  it('puts a PR comment under its line in split view once the rows are in', async () => {
    // The rows arrive after the body is built; a comment placed before that
    // finds no line and would end up as an orphan at the bottom of the file.
    setup()
    mocks.invoke.mockResolvedValue(splitRowsOfUnifiedChunk())
    const h = makeHarness({ splitView: true })
    h.data.existingComments = [{ id: 7, path: 'src/a.ts', line: 1, body: 'aquí', user: { login: 'x' } } as unknown as GhComment]
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    view.injectExistingComments()
    await flush()

    const bubble = h.dom.diffView.querySelector('.review-existing-comment')!
    expect(bubble.previousElementSibling?.classList.contains('review-split-row')).toBe(true)
    expect(h.dom.diffView.querySelector('.review-comment-orphans')).toBeNull()
  })

  it('resets focused file index on every render', () => {
    setup()
    const h = makeHarness()
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    expect(h.state.resetFocusedFileIdx).toHaveBeenCalled()
  })
})

describe('applyVisibility', () => {
  it('hides files that do not match the active type filter', async () => {
    setup()
    const h = makeHarness({
      lastFiles: [makeFile({ file: 'src/a.ts', state: 'M' }), makeFile({ file: 'src/b.ts', state: 'A' })],
      fileTypeFilter: 'A',
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await settle()
    const [a, b] = [...h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')]
    expect(a.classList.contains('hidden')).toBe(true)
    expect(b.classList.contains('hidden')).toBe(false)
  })

  it('hides files without comments when the commented filter is active', async () => {
    setup()
    const h = makeHarness({
      lastFiles: [makeFile({ file: 'src/a.ts' }), makeFile({ file: 'src/b.ts' })],
      existingComments: [{ id: 1, path: 'src/b.ts', line: 1, body: 'x', user: { login: 'u' }, html_url: '' }],
      fileTypeFilter: 'commented',
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    await settle()
    const [a, b] = [...h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')]
    expect(a.classList.contains('hidden')).toBe(true)
    expect(b.classList.contains('hidden')).toBe(false)
  })

  it('hides files that do not match the search text', async () => {
    setup()
    const h = makeHarness({ lastFiles: [makeFile({ file: 'src/a.ts' }), makeFile({ file: 'src/b.ts' })] })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffSearchInput.value = 'b.ts'
    view.applyVisibility()
    await settle()
    const [a, b] = [...h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')]
    expect(a.classList.contains('hidden')).toBe(true)
    expect(b.classList.contains('hidden')).toBe(false)
  })

  it('counts the filters over what the search finds, as the cli and the phone do', async () => {
    setup()
    const h = makeHarness({ lastFiles: [makeFile({ file: 'src/a.ts' }), makeFile({ file: 'src/b.ts' })] })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffSearchInput.value = 'b.ts'
    view.applyVisibility()
    await settle()
    expect(mocks.invoke).toHaveBeenCalledWith('review_file_filter', expect.objectContaining({ search: 'b.ts' }))
    expect(h.dom.filterBar.textContent).toContain('All 1')
  })

  it('re-applies visibility automatically when the search input fires', async () => {
    setup()
    const h = makeHarness({ lastFiles: [makeFile({ file: 'src/a.ts' }), makeFile({ file: 'src/b.ts' })] })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffSearchInput.value = 'a.ts'
    h.dom.diffSearchInput.dispatchEvent(new Event('input'))
    await settle()
    const [a, b] = [...h.dom.diffView.querySelectorAll<HTMLElement>('.review-file-detail')]
    expect(a.classList.contains('hidden')).toBe(false)
    expect(b.classList.contains('hidden')).toBe(true)
  })
})

describe('viewed checkbox', () => {
  it('calls setFileViewed and marks the file viewed', () => {
    setup()
    const h = makeHarness()
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    const cb = h.dom.diffView.querySelector<HTMLInputElement>('.review-viewed-cb')!
    cb.checked = true
    cb.dispatchEvent(new Event('change'))
    expect(h.setFileViewed).toHaveBeenCalledWith('src/a.ts', true)
    expect(h.dom.diffView.querySelector('.review-file-detail')?.classList.contains('review-file-viewed')).toBe(true)
  })
})

describe('editor button', () => {
  it('opens the file in the editor with the full repo path', () => {
    setup()
    const h = makeHarness({ repoPath: '/my/repo' })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffView.querySelector<HTMLElement>('.review-editor-btn')!.click()
    expect(mocks.invoke).toHaveBeenCalledWith('open_in_editor', { path: '/my/repo/src/a.ts' })
  })
})

describe('file comment button', () => {
  it('sends a file-level comment through gh_pr_comment and shows the sent link', async () => {
    setup()
    mocks.invoke.mockResolvedValueOnce('https://github.com/x/y/pull/42#comment')
    const h = makeHarness({ currentPrNumber: 42 })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffView.querySelector<HTMLElement>('.review-file-comment-btn')!.click()
    const textarea = h.dom.diffView.querySelector<HTMLTextAreaElement>('.review-file-comment-form textarea')!
    textarea.value = 'looks good'
    const sendBtn = h.dom.diffView.querySelector<HTMLButtonElement>('.review-file-comment-form .review-comment-btn')!
    sendBtn.click()
    await vi.waitFor(() => expect(h.showSentLink).toHaveBeenCalled())
    expect(mocks.invoke).toHaveBeenCalledWith('gh_pr_comment', { path: '/repo', branch: '42', body: '**src/a.ts**\n\nlooks good' })
  })

  it('does not send when there is no active PR', () => {
    setup()
    const h = makeHarness({ currentPrNumber: null })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    h.dom.diffView.querySelector<HTMLElement>('.review-file-comment-btn')!.click()
    const textarea = h.dom.diffView.querySelector<HTMLTextAreaElement>('.review-file-comment-form textarea')!
    textarea.value = 'no pr yet'
    h.dom.diffView.querySelector<HTMLButtonElement>('.review-file-comment-form .review-comment-btn')!.click()
    expect(mocks.invoke).not.toHaveBeenCalledWith('gh_pr_comment', expect.anything())
  })
})

describe('injectExistingComments', () => {
  it('injects a bubble inline next to the matching line once its lines are in, and calls updateCommentNav', async () => {
    setup()
    const h = makeHarness({
      existingComments: [{ id: 7, path: 'src/a.ts', line: 1, body: 'hi', user: { login: 'u' }, html_url: '' }],
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    // The body's lines come from the core; their arrival places the comments.
    await settle()
    expect(h.buildCommentBubble).toHaveBeenCalledTimes(1)
    expect(h.dom.diffView.querySelector('.review-existing-comment')).toBeTruthy()
    expect(h.dom.diffView.querySelector('.review-comment-orphans')).toBeFalsy()
    expect(h.updateCommentNav).toHaveBeenCalled()
  })

  it('puts comments whose line is not in the diff into an orphan section', () => {
    setup()
    const h = makeHarness({
      existingComments: [{ id: 9, path: 'src/a.ts', line: 999, body: 'gone', user: { login: 'u' }, html_url: '' }],
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    view.injectExistingComments()
    expect(h.dom.diffView.querySelector('.review-comment-orphans')).toBeTruthy()
  })
})

describe('updateCommentBadges', () => {
  it('shows a badge with the comment count for a file and hides it when empty', () => {
    setup()
    const h = makeHarness({
      existingComments: [{ id: 1, path: 'src/a.ts', line: 1, body: 'x', user: { login: 'u' }, html_url: '' }],
    })
    const view = buildReviewDiffView(h.dom, h.state)
    view.renderFiles()
    view.updateCommentBadges()
    const badge = h.dom.diffView.querySelector<HTMLElement>('.review-comment-badge')!
    expect(badge.classList.contains('hidden')).toBe(false)
    expect(badge.textContent).toContain('1')

    h.data.existingComments = []
    view.updateCommentBadges()
    expect(badge.classList.contains('hidden')).toBe(true)
  })
})
