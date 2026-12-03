// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown) => [] as unknown) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { buildFileDiffRenderers, SPLIT_READY_EVENT } from '../../../src/panels/review/reviewFileDiff'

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
  it('marks added and removed lines in the unified view', () => {
    const { renderers } = setup()
    const el = renderers.buildFileDiff(DIFF, 'src/a.ts')
    expect(el.querySelectorAll('.tasks-diff-line-add')).toHaveLength(2)
    expect(el.querySelectorAll('.tasks-diff-line-del')).toHaveLength(1)
  })

  it('keeps the file path on the container so a comment knows where it goes', () => {
    const { renderers } = setup()
    expect(renderers.buildFileDiff(DIFF, 'src/a.ts').dataset.filepath).toBe('src/a.ts')
    expect(renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts').dataset.filepath).toBe('src/a.ts')
  })

  it('numbers the lines of the new file, not of the diff', () => {
    const { renderers } = setup()
    const lines = [...renderers.buildFileDiff(DIFF, 'src/a.ts').querySelectorAll<HTMLElement>('[data-line]')]
    expect(lines.map(l => l.dataset.line)).toEqual(['1', '2', '3'])
  })

  it('draws the side-by-side view from the shared rows and says when they are in', async () => {
    mocks.invoke.mockResolvedValue(SPLIT_ROWS)
    const { renderers } = setup()
    const el = renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts')
    const ready = vi.fn()
    el.addEventListener(SPLIT_READY_EVENT, ready)
    await flush()

    expect(mocks.invoke).toHaveBeenCalledWith('git_diff_split_rows', { patch: DIFF })
    const rows = el.querySelectorAll('.review-split-row')
    expect(rows).toHaveLength(3)
    expect(rows[1].querySelector('.review-split-cell--del')?.textContent).toContain('const viejo = 2')
    expect(rows[2].querySelector('.review-split-cell--left.review-split-cell--empty')).not.toBeNull()
    expect(el.querySelector<HTMLElement>('.review-split-cell--right[data-line="3"]')).not.toBeNull()
    expect(ready).toHaveBeenCalledTimes(1)
  })

  it('falls back to the unified view when the rows cannot be had', async () => {
    mocks.invoke.mockRejectedValue(new Error('no backend'))
    const { renderers } = setup()
    const parent = document.createElement('div')
    const ready = vi.fn()
    parent.addEventListener(SPLIT_READY_EVENT, ready)
    parent.append(renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts'))
    await flush()

    expect(parent.querySelector('.review-split-row')).toBeNull()
    expect(parent.querySelectorAll('.tasks-diff-line-add')).toHaveLength(2)
    expect(ready).toHaveBeenCalledTimes(1)
  })

  it('wires drag-to-select in both views', () => {
    const { renderers, createLineRangeSelector } = setup()
    renderers.buildFileDiff(DIFF, 'src/a.ts')
    renderers.buildFileDiffSideBySide(DIFF, 'src/a.ts')
    expect(createLineRangeSelector).toHaveBeenCalledTimes(2)
  })

  it('renders an empty diff without throwing', () => {
    const { renderers } = setup()
    expect(renderers.buildFileDiff('', 'src/a.ts').querySelectorAll('.tasks-diff-line-add')).toHaveLength(0)
  })
})
describe('cómo se arma el bloque', () => {
  it('lo monta de una vez y engancha el botón por delegación', () => {
    // Una escucha por línea eran dos mil escuchas por fichero. Con el bloque
    // armado de golpe hay una sola, en el contenedor.
    const { renderers, createLineRangeSelector } = setup()
    const el = renderers.buildFileDiff(DIFF, 'src/a.ts')
    document.body.append(el)

    const button = el.querySelector<HTMLElement>('.review-line-comment-btn')!
    button.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))

    const selector = createLineRangeSelector.mock.results[0]?.value as { start: ReturnType<typeof vi.fn> }
    expect(selector.start).toHaveBeenCalledWith(1)
    el.remove()
  })
})
