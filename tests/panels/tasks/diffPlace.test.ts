// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { isPicking, swapKeepingPlace } from '../../../src/panels/tasks/diffRedraw'

function diffWith(files: string[]): HTMLElement {
  const wrap = document.createElement('div')
  wrap.className = 'tasks-diff'
  for (const name of files) {
    const details = document.createElement('details')
    details.className = 'tasks-diff-file'
    details.dataset.file = name
    const check = Object.assign(document.createElement('input'), { type: 'checkbox', className: 'tasks-diff-check' })
    details.append(check)
    wrap.append(details)
  }
  return wrap
}

// While an agent edits, the diff is replaced every few seconds: the scroll
// went back to the top, the open files closed, and the files and hunks picked
// for a commit were forgotten (or would have pointed at other hunks).
describe('replacing a refreshed diff', () => {
  it('keeps the scroll and the files that were open', () => {
    const pane = document.createElement('div')
    const shown = diffWith(['a.ts', 'b.ts'])
    pane.append(shown)
    shown.scrollTop = 420
    shown.querySelector<HTMLDetailsElement>('[data-file="b.ts"]')!.open = true

    const fresh = diffWith(['a.ts', 'b.ts', 'c.ts'])
    swapKeepingPlace(pane, fresh)

    expect(pane.firstElementChild).toBe(fresh)
    expect(fresh.scrollTop).toBe(420)
    expect(fresh.querySelector<HTMLDetailsElement>('[data-file="b.ts"]')!.open).toBe(true)
    expect(fresh.querySelector<HTMLDetailsElement>('[data-file="a.ts"]')!.open).toBe(false)
  })

  it('shows the new diff as it is when nothing was shown before', () => {
    const pane = document.createElement('div')
    const fresh = diffWith(['a.ts'])
    swapKeepingPlace(pane, fresh)
    expect(pane.firstElementChild).toBe(fresh)
  })

  it('waits while files or hunks are picked for a commit', () => {
    const shown = diffWith(['a.ts'])
    expect(isPicking(shown)).toBe(false)

    shown.querySelector<HTMLInputElement>('.tasks-diff-check')!.checked = true
    expect(isPicking(shown)).toBe(true)

    const partly = diffWith(['a.ts'])
    const hunk = Object.assign(document.createElement('input'), { type: 'checkbox', className: 'tasks-hunk-check', checked: true })
    partly.append(hunk)
    expect(isPicking(partly)).toBe(true)
  })
})
