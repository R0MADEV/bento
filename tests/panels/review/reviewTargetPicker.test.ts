// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => [] as unknown),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { buildReviewTargetPicker, type ReviewTargetState } from '../../../src/panels/review/reviewTargetPicker'
import type { GhPr } from '../../../src/panels/review/reviewFormat'

function setup() {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'en')
  mocks.invoke.mockReset()
  mocks.invoke.mockResolvedValue([])
}

function makeRefs() {
  return {
    targetInput: Object.assign(document.createElement('input'), { type: 'text' }),
    suggestions: document.createElement('div'),
    branchInput: Object.assign(document.createElement('input'), { type: 'text' }),
    branchDropdown: document.createElement('div'),
  }
}

const prs: GhPr[] = [
  { number: 1, title: 'Fix login', url: '', headRefName: 'feat/login', baseRefName: 'main', author: { login: 'alice' } },
  { number: 2, title: 'Add payments', url: '', headRefName: 'feat/payments', baseRefName: 'main', author: { login: 'bob' } },
]

function makeHarness(overrides: Partial<{ repoPath: string; allBranches: string[]; selectedBranch: string; baseBranch: string; openPrs: GhPr[]; currentPrNumber: number | null }> = {}) {
  const refs = makeRefs()
  const data = {
    repoPath: '/repo',
    allBranches: ['origin/main', 'origin/feat/login', 'origin/feat/payments'],
    selectedBranch: '',
    baseBranch: 'origin/main',
    openPrs: [] as GhPr[],
    currentPrNumber: null as number | null,
    ...overrides,
  }
  const selectBranch = vi.fn()
  const loadDiff = vi.fn()
  const state: ReviewTargetState = {
    repoPath: () => data.repoPath,
    allBranches: () => data.allBranches,
    selectedBranch: () => data.selectedBranch,
    baseBranch: () => data.baseBranch,
    setBaseBranch: value => { data.baseBranch = value },
    openPrs: () => data.openPrs,
    setOpenPrs: list => { data.openPrs = list },
    currentPrNumber: () => data.currentPrNumber,
    selectBranch,
    loadDiff,
  }
  return { refs, state, data, selectBranch, loadDiff }
}

const open = (input: HTMLInputElement): void => { input.dispatchEvent(new Event('focus')) }

describe('what to review, picked as Tasks names a new task', () => {
  it('suggests the open PRs first, then the branches, the one shown marked', () => {
    setup()
    const h = makeHarness({ openPrs: prs, selectedBranch: 'origin/main' })
    buildReviewTargetPicker(h.refs, h.state)
    open(h.refs.targetInput)
    const items = [...h.refs.suggestions.querySelectorAll<HTMLElement>('.review-target-item')]
    expect(items.map(item => item.dataset.kind)).toEqual(['pr', 'pr', 'branch', 'branch', 'branch'])
    expect(items[0].textContent).toContain('#1 Fix login')
    expect(items.find(item => item.textContent === 'origin/main')?.classList.contains('review-target-item--active')).toBe(true)
    expect(h.refs.suggestions.classList.contains('hidden')).toBe(false)
  })

  it('narrows the suggestions to what is typed', () => {
    setup()
    const h = makeHarness({ openPrs: prs })
    buildReviewTargetPicker(h.refs, h.state)
    h.refs.targetInput.value = 'payments'
    h.refs.targetInput.dispatchEvent(new Event('input'))
    const items = h.refs.suggestions.querySelectorAll<HTMLElement>('.review-target-item')
    expect([...items].map(item => item.dataset.kind)).toEqual(['pr', 'branch'])
  })

  it('says so when nothing matches', () => {
    setup()
    const h = makeHarness()
    buildReviewTargetPicker(h.refs, h.state)
    h.refs.targetInput.value = 'zzz'
    h.refs.targetInput.dispatchEvent(new Event('input'))
    expect(h.refs.suggestions.querySelector('.review-target-empty')).not.toBeNull()
  })

  it('picking a branch opens it, as the old list of branches did', () => {
    setup()
    const h = makeHarness()
    buildReviewTargetPicker(h.refs, h.state)
    open(h.refs.targetInput)
    const branch = [...h.refs.suggestions.querySelectorAll<HTMLElement>('[data-kind="branch"]')].find(item => item.textContent === 'origin/feat/login')!
    branch.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
    expect(h.selectBranch).toHaveBeenCalledWith('origin/feat/login')
    expect(h.refs.targetInput.value).toBe('origin/feat/login')
    expect(h.refs.suggestions.classList.contains('hidden')).toBe(true)
  })

  it('picking a PR asks the core which branches it is and sets the base', async () => {
    setup()
    mocks.invoke.mockImplementation(async (...args: unknown[]) => {
      const [, payload] = args as [string, { reference: string }]
      return payload.reference === 'main' ? 'main' : `origin/${payload.reference}`
    })
    const h = makeHarness({ openPrs: prs })
    buildReviewTargetPicker(h.refs, h.state)
    open(h.refs.targetInput)
    h.refs.suggestions.querySelector<HTMLElement>('[data-kind="pr"]')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
    await vi.waitFor(() => expect(h.selectBranch).toHaveBeenCalledWith('origin/feat/login'))
    expect(mocks.invoke).toHaveBeenCalledWith('review_branch_for', expect.objectContaining({ reference: 'feat/login' }))
    expect(h.data.baseBranch).toBe('main')
    expect(h.refs.branchInput.value).toBe('main')
  })

  it('Escape closes the suggestions', () => {
    setup()
    const h = makeHarness()
    buildReviewTargetPicker(h.refs, h.state)
    open(h.refs.targetInput)
    h.refs.targetInput.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(h.refs.suggestions.classList.contains('hidden')).toBe(true)
  })

  it('follows a new list of branches or PRs only while the suggestions are open', () => {
    setup()
    const h = makeHarness()
    const picker = buildReviewTargetPicker(h.refs, h.state)
    picker.refreshSuggestions()
    expect(h.refs.suggestions.children).toHaveLength(0)
    open(h.refs.targetInput)
    h.data.allBranches = ['origin/main']
    picker.refreshSuggestions()
    expect(h.refs.suggestions.querySelectorAll('[data-kind="branch"]')).toHaveLength(1)
  })
})

describe('loadPrList', () => {
  it('does nothing without a repo path', async () => {
    setup()
    const h = makeHarness({ repoPath: '' })
    await buildReviewTargetPicker(h.refs, h.state).loadPrList()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('fetches and stores open PRs', async () => {
    setup()
    mocks.invoke.mockResolvedValue(prs)
    const h = makeHarness()
    await buildReviewTargetPicker(h.refs, h.state).loadPrList()
    expect(mocks.invoke).toHaveBeenCalledWith('gh_pr_list_open', { path: '/repo' })
    expect(h.data.openPrs).toEqual(prs)
  })

  it('clears the PR list on failure instead of throwing', async () => {
    setup()
    mocks.invoke.mockRejectedValue(new Error('boom'))
    const h = makeHarness({ openPrs: prs })
    await expect(buildReviewTargetPicker(h.refs, h.state).loadPrList()).resolves.toBeUndefined()
    expect(h.data.openPrs).toEqual([])
  })
})

describe('the base branch, in the review settings', () => {
  it('filters branches by the base input and hides when nothing matches', () => {
    setup()
    const h = makeHarness()
    const picker = buildReviewTargetPicker(h.refs, h.state)
    h.refs.branchInput.value = 'zzz'
    picker.renderBaseDropdown()
    expect(h.refs.branchDropdown.classList.contains('hidden')).toBe(true)
  })

  it('selecting an option sets the base branch and reloads the diff when a branch is active', () => {
    setup()
    const h = makeHarness({ selectedBranch: 'origin/feat/login' })
    const picker = buildReviewTargetPicker(h.refs, h.state)
    picker.renderBaseDropdown()
    h.refs.branchDropdown.querySelector<HTMLElement>('.review-branch-option')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
    expect(h.data.baseBranch).toBe('origin/main')
    expect(h.loadDiff).toHaveBeenCalled()
  })

  it('pressing Enter normalizes colon syntax into the base branch', () => {
    setup()
    const h = makeHarness({ selectedBranch: 'origin/feat/login', baseBranch: 'origin/develop' })
    buildReviewTargetPicker(h.refs, h.state)
    h.refs.branchInput.value = 'origin:main'
    h.refs.branchInput.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
    expect(h.refs.branchInput.value).toBe('origin/main')
    expect(h.data.baseBranch).toBe('origin/main')
    expect(h.loadDiff).toHaveBeenCalled()
  })
})
