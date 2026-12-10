// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown) => [] as unknown) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { buildFileDiffRenderers, DIFF_READY_EVENT } from '../../../src/panels/review/reviewFileDiff'

const flush = (): Promise<void> => new Promise(resolve => setTimeout(resolve, 0))

// What `git_diff_split_rows` answers for DIFF (`bento_review::diff_lines`).
const line = (kind: string, oldNo: number | null, newNo: number | null, text: string) => ({ kind, file: 'src/a.ts', oldNo, newNo, text })
const same = (l: ReturnType<typeof line>) => ({ left: l, right: l })
const SPLIT_ROWS = [
  same(line('hunk', null, null, '@@ -1,3 +1,4 @@')),
  same(line('context', 1, 1, 'const sin = 1')),
  { left: line('removed', 2, null, 'const viejo = 2'), right: line('added', null, 2, 'const nuevo = 2') },
  { left: null, right: line('added', null, 3, 'const extra = 3') },
]

// What `git_diff_lines` answers for DIFF: the same count, in one column.
const LINES = [
  line('hunk', null, null, '@@ -1,3 +1,4 @@'),
  line('context', 1, 1, 'const sin = 1'),
  line('removed', 2, null, 'const viejo = 2'),
  line('added', null, 2, 'const nuevo = 2'),
  line('added', null, 3, 'const extra = 3'),
]

// The core's answer to each command, so either view can ask.
function backend(): void {
  mocks.invoke.mockImplementation(async (cmd: string) => cmd === 'git_diff_lines' ? LINES : SPLIT_ROWS)
}

const DIFF = [
  '@@ -1,3 +1,4 @@',
  ' const sin = 1',
  '-const viejo = 2',
  '+const nuevo = 2',
  '+const extra = 3',
].join('\n')

function setup() {
  const makeLineForm = vi.fn(() => document.createElement('form'))
  const start = vi.fn()
  const createLineRangeSelector = vi.fn(() => ({ start }))
  const renderers = buildFileDiffRenderers({ makeLineForm, createLineRangeSelector })
  return { renderers, makeLineForm, createLineRangeSelector }
}

describe('file diff renderers', () => {
  it('marks added and removed lines in the unified view', async () => {
    backend()
    const { renderers } = setup()
    const el = renderers.buildFileDiff(DIFF, 'src/a.ts')
    await flush()
    expect(el.querySelectorAll('.tasks-diff-line-add')).toHaveLength(2)
    expect(el.querySelectorAll('.tasks-diff-line-del')).toHaveLength(1)
  })

  it('keeps the file path on the container so a comment knows where it goes', () => {
    const { renderers } = setup()
    expect(renderers.buildFileDiff(DIFF, 'src/a.ts').dataset.filepath).toBe('src/a.ts')
    expect(renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts').dataset.filepath).toBe('src/a.ts')
  })

  it('numbers the unified view with the shared count and says when it is in', async () => {
    backend()
    const { renderers } = setup()
    const el = renderers.buildFileDiff(DIFF, 'src/a.ts')
    const ready = vi.fn()
    el.addEventListener(DIFF_READY_EVENT, ready)
    await flush()

    expect(mocks.invoke).toHaveBeenCalledWith('git_diff_lines', { patch: DIFF })
    const numbers: string[] = []
    for (const l of el.querySelectorAll<HTMLElement>('[data-line]')) numbers.push(l.dataset.line ?? '')
    expect(numbers).toEqual(['1', '2', '3'])
    expect(ready).toHaveBeenCalledTimes(1)
  })

  it('does not count git notes as lines: the shared count is what anchors comments', async () => {
    // `\ No newline at end of file` is about the line before; counting it
    // put every later comment one line off.
    mocks.invoke.mockResolvedValue([
      line('hunk', null, null, '@@ -1 +1,2 @@'),
      line('removed', 1, null, 'a'),
      line('added', null, 1, 'b'),
      line('added', null, 2, 'c'),
    ])
    const { renderers } = setup()
    const el = renderers.buildFileDiff('@@ -1 +1,2 @@\n-a\n\\ No newline at end of file\n+b\n+c', 'src/a.ts')
    await flush()
    expect(el.querySelector<HTMLElement>('[data-line="2"]')?.textContent).toContain('c')
  })

  it('draws the side-by-side view from the shared rows and says when they are in', async () => {
    mocks.invoke.mockResolvedValue(SPLIT_ROWS)
    const { renderers } = setup()
    const el = renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts')
    const ready = vi.fn()
    el.addEventListener(DIFF_READY_EVENT, ready)
    await flush()

    expect(mocks.invoke).toHaveBeenCalledWith('git_diff_split_rows', { patch: DIFF })
    const rows = el.querySelectorAll('.review-split-row')
    expect(rows).toHaveLength(3)
    expect(rows[1].querySelector('.review-split-cell--del')?.textContent).toContain('const viejo = 2')
    expect(rows[2].querySelector('.review-split-cell--left.review-split-cell--empty')).not.toBeNull()
    expect(el.querySelector<HTMLElement>('.review-split-cell--right[data-line="3"]')).not.toBeNull()
    expect(ready).toHaveBeenCalledTimes(1)
  })

  it('shows the raw patch, without anchors, when the lines cannot be had', async () => {
    mocks.invoke.mockRejectedValue(new Error('no backend'))
    const { renderers } = setup()
    const split = renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts')
    const unified = renderers.buildFileDiff(DIFF, 'src/a.ts')
    const ready = vi.fn()
    split.addEventListener(DIFF_READY_EVENT, ready)
    unified.addEventListener(DIFF_READY_EVENT, ready)
    await flush()

    for (const el of [split, unified]) {
      expect(el.querySelector('[data-line]')).toBeNull()
      expect(el.querySelector('.review-diff-raw')?.textContent).toBe(DIFF)
    }
    expect(ready).toHaveBeenCalledTimes(2)
  })

  it('wires drag-to-select in both views', () => {
    const { renderers, createLineRangeSelector } = setup()
    renderers.buildFileDiff(DIFF, 'src/a.ts')
    renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts')
    expect(createLineRangeSelector).toHaveBeenCalledTimes(2)
  })

  it('renders an empty diff without throwing', async () => {
    mocks.invoke.mockResolvedValue([])
    const { renderers } = setup()
    const el = renderers.buildFileDiff('', 'src/a.ts')
    await flush()
    expect(el.querySelectorAll('.tasks-diff-line-add')).toHaveLength(0)
  })
})
describe('how the block is built', () => {
  it('builds it in one go and wires the button by delegation', async () => {
    // One listener per line meant two thousand listeners per file. With the block
    // built in one go there is a single one, on the container.
    backend()
    const { renderers, createLineRangeSelector } = setup()
    const el = renderers.buildFileDiff(DIFF, 'src/a.ts')
    await flush()
    document.body.append(el)

    const button = el.querySelector<HTMLElement>('.review-line-comment-btn')!
    button.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))

    const selector = createLineRangeSelector.mock.results[0]?.value as { start: ReturnType<typeof vi.fn> }
    expect(selector.start).toHaveBeenCalledWith(1)
    el.remove()
  })
})
