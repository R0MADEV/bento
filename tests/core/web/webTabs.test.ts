import { describe, it, expect } from 'vitest'
import { activateTab, closeTab, emptyTabs, followTab, hasPages, openTab, openedFrom, pendingLoad, tabLabel } from '../../../src/core/web/webTabs'

const ids = () => { let n = 0; return () => `t${++n}` }

describe('webTabs', () => {
  it('opens a tab and makes it the active one', () => {
    const next = ids()
    const { state, tab } = openTab(emptyTabs(), { url: 'https://a.com/' }, next)
    expect(state.tabs).toEqual([tab])
    expect(state.active).toBe('t1')
  })

  it('opens each worktree in its own tab, named after its branch', () => {
    const next = ids()
    let state = openTab(emptyTabs(), { url: 'http://localhost:3001', title: 'feat/a', session: '/w/a' }, next).state
    state = openTab(state, { url: 'http://localhost:3002', title: 'feat/b', session: '/w/b' }, next).state
    expect(state.tabs.map(t => t.title)).toEqual(['feat/a', 'feat/b'])
    expect(state.active).toBe('t2')
  })

  it('goes back to the tab a worktree already has instead of opening another', () => {
    const next = ids()
    let state = openTab(emptyTabs(), { url: 'http://localhost:3001', session: '/w/a' }, next).state
    state = openTab(state, { url: 'https://b.com/' }, next).state
    const again = openTab(state, { url: 'http://localhost:3001', session: '/w/a' }, next)
    expect(again.created).toBe(false)
    expect(again.state.tabs).toHaveLength(2)
    expect(again.state.active).toBe('t1')
  })

  it('opens a second tab for the same address when it is not a worktree', () => {
    const next = ids()
    const state = openTab(emptyTabs(), { url: 'https://a.com/' }, next).state
    expect(openTab(state, { url: 'https://a.com/' }, next).state.tabs).toHaveLength(2)
  })

  it('activates the neighbour on the right when the active tab closes, else the left one', () => {
    const next = ids()
    let state = emptyTabs()
    for (const url of ['https://a.com/', 'https://b.com/', 'https://c.com/']) state = openTab(state, { url }, next).state
    state = activateTab(state, 't2')
    expect(closeTab(state, 't2').active).toBe('t3')
    expect(closeTab(activateTab(state, 't3'), 't3').active).toBe('t2')
  })

  it('keeps the active tab when a background one closes', () => {
    const next = ids()
    let state = openTab(emptyTabs(), { url: 'https://a.com/' }, next).state
    state = openTab(state, { url: 'https://b.com/' }, next).state
    expect(closeTab(state, 't1').active).toBe('t2')
  })

  it('has no active tab once the last one closes', () => {
    const next = ids()
    const state = openTab(emptyTabs(), { url: 'https://a.com/' }, next).state
    expect(closeTab(state, 't1')).toEqual(emptyTabs())
  })

  it('ignores activating a tab that does not exist', () => {
    const state = openTab(emptyTabs(), { url: 'https://a.com/' }, ids()).state
    expect(activateTab(state, 'nope')).toBe(state)
  })

  it('follows the page a tab reached', () => {
    const state = openTab(emptyTabs(), { url: 'https://a.com/' }, ids()).state
    expect(followTab(state, 't1', 'https://a.com/docs').tabs[0].url).toBe('https://a.com/docs')
  })

  it('labels a tab by its title, else by its host, else as new', () => {
    expect(tabLabel({ id: 't', url: 'http://localhost:3001', title: 'feat/a' }, 'Nueva')).toBe('feat/a')
    expect(tabLabel({ id: 't', url: 'https://docs.rs/tauri', title: '' }, 'Nueva')).toBe('docs.rs')
    expect(tabLabel({ id: 't', url: '', title: '' }, 'Nueva')).toBe('Nueva')
  })
})

describe('openedFrom', () => {
  it('opens what a worktree tab asks for in that worktree session, named after it', () => {
    const opener = { id: 't1', url: 'http://localhost:33100/platform/', title: 'feat/x', session: '/w/x' }
    expect(openedFrom(opener, 'http://localhost:33100/brand/?target=1&token=abc')).toEqual({
      url: 'http://localhost:33100/brand/?target=1&token=abc',
      title: 'feat/x',
      session: '/w/x',
    })
  })

  it('opens what a plain tab asks for as a plain tab, named by its host', () => {
    const opener = { id: 't1', url: 'https://a.com/', title: '' }
    expect(openedFrom(opener, 'https://b.com/page')).toEqual({ url: 'https://b.com/page' })
  })
})

describe('background tabs', () => {
  it('opens a background tab without taking the active one', () => {
    const next = ids()
    let state = openTab(emptyTabs(), { url: 'https://a.com/' }, next).state
    state = openTab(state, { url: 'https://b.com/', background: true }, next).state
    expect(state.tabs).toHaveLength(2)
    expect(state.active).toBe('t1')
  })

  it('loads the active tab only when its page is not loaded yet', () => {
    const next = ids()
    let state = openTab(emptyTabs(), { url: 'https://a.com/' }, next).state
    state = openTab(state, { url: 'https://b.com/', background: true }, next).state
    expect(pendingLoad(state, new Set(['t1']))).toBeUndefined()
    expect(pendingLoad(activateTab(state, 't2'), new Set(['t1']))).toBe('https://b.com/')
  })

  it('a blank tab has nothing to load', () => {
    expect(pendingLoad(openTab(emptyTabs(), { url: '' }, ids()).state, new Set())).toBeUndefined()
  })
})

describe('the blank tab a view starts with', () => {
  it('is taken by the first page asked for, keeping its place', () => {
    let n = 0
    const next = () => `t${++n}`
    const start = openTab(emptyTabs(), { url: '' }, next).state
    const { state, tab, created } = openTab(start, { url: 'http://localhost:20100/', session: '/w/a' }, next)
    expect(state.tabs).toHaveLength(1)
    expect(tab).toEqual({ id: 't1', url: 'http://localhost:20100/', title: '', session: '/w/a' })
    expect(state.active).toBe('t1')
    expect(created).toBe(true)
  })

  it("is taken by a worktree's blank tab, which brings its session", () => {
    let n = 0
    const next = () => `t${++n}`
    const start = openTab(emptyTabs(), { url: '' }, next).state
    const { state } = openTab(start, { url: '', title: 'feat-a', session: '/w/a' }, next)
    expect(state.tabs).toEqual([{ id: 't1', url: '', title: 'feat-a', session: '/w/a' }])
  })

  it('is not replaced by another plain blank tab (the + button)', () => {
    let n = 0
    const next = () => `t${++n}`
    const start = openTab(emptyTabs(), { url: '' }, next).state
    expect(openTab(start, { url: '' }, next).state.tabs).toHaveLength(2)
  })

  it('is kept once there are other tabs', () => {
    let n = 0
    const next = () => `t${++n}`
    const two = openTab(openTab(emptyTabs(), { url: '' }, next).state, { url: '' }, next).state
    expect(openTab(two, { url: 'https://a.com/' }, next).state.tabs).toHaveLength(3)
  })
})

describe('whether any page is open', () => {
  it('a browser with only its blank tab has none, so its pages are looked for again', () => {
    expect(hasPages(emptyTabs())).toBe(false)
    let counter = 0
    const next = (): string => `t${++counter}`
    const blank = openTab(emptyTabs(), { url: '' }, next).state
    expect(hasPages(blank)).toBe(false)
    const withPage = openTab(blank, { url: 'http://localhost:20225/aps/' }, next).state
    expect(hasPages(withPage)).toBe(true)
  })
})

describe("a worktree browser's blank tab", () => {
  it('already belongs to the worktree and takes its first page instead of staying behind empty', () => {
    let counter = 0
    const next = (): string => `t${++counter}`
    const blank = openTab(emptyTabs(), { url: '', session: '/w/app-x' }, next).state
    const opened = openTab(blank, { url: 'http://localhost:20225', session: '/w/app-x' }, next).state
    expect(opened.tabs.length).toBe(1)
    expect(opened.tabs[0].url).toBe('http://localhost:20225')
    expect(opened.tabs[0].session).toBe('/w/app-x')
  })

  it("never takes another worktree's page", () => {
    let counter = 0
    const next = (): string => `t${++counter}`
    const blank = openTab(emptyTabs(), { url: '', session: '/w/app-x' }, next).state
    const opened = openTab(blank, { url: 'http://localhost:1', session: '/w/app-y' }, next).state
    expect(opened.tabs.length).toBe(2)
  })
})
