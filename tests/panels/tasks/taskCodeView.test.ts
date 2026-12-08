// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { renderPatchHtml, renderSplitRowsHtml } from '../../../src/panels/tasks/TaskCodeView'

const parse = (html: string): Document => new DOMParser().parseFromString(`<div>${html}</div>`, 'text/html')
const line = (kind: string, oldNo: number | null, newNo: number | null, text: string) => ({ kind, file: 'notes.txt', oldNo, newNo, text }) as never
const same = (l: never) => ({ left: l, right: l })

describe('renderSplitRowsHtml', () => {
  it('draws the shared rows side by side with their line numbers', () => {
    const doc = parse(renderSplitRowsHtml([
      same(line('hunk', null, null, '@@ -7 +7,2 @@')),
      { left: line('removed', 7, null, 'a'), right: line('added', null, 7, 'b') },
      { left: null, right: line('added', null, 8, 'c') },
    ], 'notes.txt'))
    const rows = [...doc.querySelectorAll('.review-split-row')]
    expect(rows).toHaveLength(2)
    expect(doc.querySelector('.review-split-hunk')?.textContent).toBe('@@ -7 +7,2 @@')
    expect(rows[0].querySelector('.review-split-cell--del .tasks-diff-line-no')?.textContent).toBe('7')
    expect(rows[0].querySelector('.review-split-cell--add .tasks-diff-line-no')?.textContent).toBe('7')
    expect(rows[1].querySelector('.review-split-cell--left.review-split-cell--empty')).not.toBeNull()
    expect(rows[1].querySelector('.review-split-cell--add .tasks-diff-line-no')?.textContent).toBe('8')
  })

  it('escapes code', () => {
    const doc = parse(renderSplitRowsHtml([same(line('context', 1, 1, '<img src=x onerror=alert(1)>'))], 'page.txt'))
    expect(doc.querySelector('img')).toBeNull()
    expect(doc.querySelector('.review-split-row')?.textContent).toContain('<img src=x')
  })

  it('leaves git\'s own header out, as the panel does', () => {
    expect(renderSplitRowsHtml([same(line('header', null, null, 'diff --git a/x b/x'))], 'x')).toBe('')
  })
})

describe('renderPatchHtml', () => {
  it('marks added, removed and hunk lines, and leaves the file headers and context plain', () => {
    const doc = parse(renderPatchHtml(['+++ b/a.ts', '--- a/a.ts', '@@ -1 +1 @@', '+new', '-old', ' same'].join('\n')))
    const classes = [...doc.querySelectorAll('.tasks-diff-code-line')].map(el => el.className)
    expect(classes).toEqual([
      'tasks-diff-code-line',
      'tasks-diff-code-line',
      'tasks-diff-code-line tasks-diff-hunk',
      'tasks-diff-code-line tasks-diff-line-add',
      'tasks-diff-code-line tasks-diff-line-del',
      'tasks-diff-code-line',
    ])
  })
})
