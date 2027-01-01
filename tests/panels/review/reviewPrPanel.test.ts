// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { buildPrPanelHeader, openLinksOutside } from '../../../src/panels/review/reviewPrPanel'

const COLLAPSED_KEY = 'bento.review.prPanelCollapsed'

function memoryStore(initial: Record<string, string> = {}): Storage {
  const data = new Map(Object.entries(initial))
  return {
    get length() { return data.size },
    clear: () => data.clear(),
    getItem: key => data.get(key) ?? null,
    key: index => [...data.keys()][index] ?? null,
    removeItem: key => { data.delete(key) },
    setItem: (key, value) => { data.set(key, value) },
  }
}

function setup(store: Storage) {
  const bar = document.createElement('div')
  const meta = document.createElement('div')
  const link = Object.assign(document.createElement('a'), { href: '#', textContent: 'PR #1' })
  meta.append(link)
  const header = buildPrPanelHeader(bar, meta, store)
  const toggle = header.querySelector('button') as HTMLButtonElement
  return { bar, header, toggle, link }
}

describe('PR panel header', () => {
  beforeEach(() => { document.body.replaceChildren() })

  it('starts open and folds the panel away on a click, remembering it', () => {
    const store = memoryStore()
    const { bar, toggle } = setup(store)
    expect(bar.classList.contains('collapsed')).toBe(false)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    toggle.click()
    expect(bar.classList.contains('collapsed')).toBe(true)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(store.getItem(COLLAPSED_KEY)).toBe('1')
    toggle.click()
    expect(bar.classList.contains('collapsed')).toBe(false)
    expect(store.getItem(COLLAPSED_KEY)).toBe('0')
  })

  it('starts folded when it was left folded', () => {
    const { bar, toggle } = setup(memoryStore({ [COLLAPSED_KEY]: '1' }))
    expect(bar.classList.contains('collapsed')).toBe(true)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
  })

  it('folds on a click on the header itself, but not on the PR link inside it', () => {
    const { bar, header, link } = setup(memoryStore())
    link.click()
    expect(bar.classList.contains('collapsed')).toBe(false)
    header.click()
    expect(bar.classList.contains('collapsed')).toBe(true)
  })
})

describe('openLinksOutside', () => {
  it('opens a link of the PR text in the browser instead of inside Bento', () => {
    const el = document.createElement('div')
    el.innerHTML = '<p>ver <a href="https://pr-174.aps.irontec.dev">preview</a></p>'
    const open = vi.fn()
    openLinksOutside(el, open)
    const link = el.querySelector('a') as HTMLAnchorElement
    const click = new MouseEvent('click', { bubbles: true, cancelable: true })
    link.dispatchEvent(click)
    expect(open).toHaveBeenCalledWith('https://pr-174.aps.irontec.dev')
    expect(click.defaultPrevented).toBe(true)
  })

  it('leaves clicks outside links alone', () => {
    const el = document.createElement('div')
    el.innerHTML = '<p>texto</p>'
    const open = vi.fn()
    openLinksOutside(el, open)
    ;(el.querySelector('p') as HTMLElement).click()
    expect(open).not.toHaveBeenCalled()
  })
})
