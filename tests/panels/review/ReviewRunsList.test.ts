// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { buildReviewRunsList } from '../../../src/panels/review/ReviewRunsList'
import type { ReviewGroup, ReviewGroupRow } from '../../../src/panels/review/reviewGroups'

function row(id: string, overrides: Partial<ReviewGroupRow> = {}): ReviewGroupRow {
  return {
    id, cwd: '/r/deitu', base: 'main', branch: `feat/${id}`, agents: 'claude', state: 'running',
    stage: null, synthesis: false, error: null, started_at: 1, ended_at: null, activity: null, ...overrides,
  }
}

function group(name: string, rows: ReviewGroupRow[]): ReviewGroup {
  return { project: `/r/${name}`, name, rows }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

function list() {
  const actions = { onSelect: vi.fn(), onStop: vi.fn(), onRelaunch: vi.fn(), onDismiss: vi.fn(), onOpenTerminal: vi.fn(), onToggleProject: vi.fn() }
  return { view: buildReviewRunsList(actions), actions }
}

const shown = (selectedId: string | null = null, collapsed: string[] = []) => ({ selectedId, collapsed: new Set(collapsed) })

describe('the reviews, as Tasks lists the tasks', () => {
  it('groups them by project, with how many each has', () => {
    const { view } = list()
    view.render([group('deitu', [row('a'), row('b')]), group('ivoz', [row('c', { cwd: '/r/ivoz' })])], shown())
    const projects = view.element.querySelectorAll('.tasks-project')
    expect(projects).toHaveLength(2)
    expect(projects[0].querySelector('.tasks-project-name')!.textContent).toBe('deitu')
    expect(projects[0].querySelector('.tasks-project-count')!.textContent).toBe('2')
    expect(projects[1].querySelectorAll('.review-run-row')).toHaveLength(1)
  })

  it('has a row per review: its branch, folder, where it is, its agents and what its agent does', () => {
    const { view } = list()
    const running = row('a', { stage: { index: 1, total: 2, agent: 'claude' }, task: '/w/deitu-a', activity: 'waiting' })
    view.render([group('deitu', [running, row('b', { state: 'done' })])], shown())
    const [first, second] = view.element.querySelectorAll<HTMLElement>('.review-run-row')
    expect(first.classList.contains('tasks-row')).toBe(true)
    expect(first.querySelector('.tasks-branch')!.textContent).toBe('feat/a')
    expect(first.querySelector('.tasks-path')!.textContent).toBe('w/deitu-a')
    expect(first.textContent).toContain('1/2 · claude')
    expect(first.textContent).toContain('esperándote')
    expect(first.textContent).toContain('claude')
    expect(second.textContent).toContain('Terminada')
  })

  it('folds a project and says which one was folded', () => {
    const { view, actions } = list()
    view.render([group('deitu', [row('a')])], shown(null, ['/r/deitu']))
    const project = view.element.querySelector<HTMLElement>('.tasks-project')!
    expect(project.classList.contains('collapsed')).toBe(true)
    project.querySelector<HTMLButtonElement>('.tasks-project-toggle')!.click()
    expect(actions.onToggleProject).toHaveBeenCalledWith('/r/deitu')
  })

  it('marks the one shown and shows a review on a click on its row', () => {
    const { view, actions } = list()
    view.render([group('deitu', [row('a'), row('b')])], shown('b'))
    const picked = view.element.querySelectorAll('.review-run-row--active')
    expect(picked).toHaveLength(1)
    expect(picked[0].textContent).toContain('feat/b')
    view.element.querySelector<HTMLElement>('.review-run-row')!.click()
    expect(actions.onSelect).toHaveBeenCalledWith(expect.objectContaining({ id: 'a' }))
  })

  /** The items of the row's ⋮ menu, as Tasks opens it. */
  const menuOf = (item: HTMLElement): HTMLButtonElement[] => {
    document.body.replaceChildren(item.closest('.review-runs')!)
    item.querySelector<HTMLButtonElement>('.tasks-actions button')!.click()
    return [...document.querySelectorAll<HTMLButtonElement>('.context-menu-item')]
  }

  it('stops, launches again or removes from the row\'s ⋮ menu, without showing it', () => {
    const { view, actions } = list()
    view.render([group('deitu', [row('a'), row('b', { state: 'failed' })])], shown())
    const [live, failed] = view.element.querySelectorAll<HTMLElement>('.review-run-row')
    menuOf(live).find(item => item.dataset.testid === 'review-run-stop')!.click()
    menuOf(failed).find(item => item.dataset.testid === 'review-run-relaunch')!.click()
    menuOf(failed).find(item => item.dataset.testid === 'review-run-dismiss')!.click()
    expect(actions.onStop).toHaveBeenCalledWith('a')
    expect(actions.onRelaunch).toHaveBeenCalledWith('b')
    expect(actions.onDismiss).toHaveBeenCalledWith('b')
    expect(actions.onSelect).not.toHaveBeenCalled()
  })

  it('opens the terminal of a review done in one, from its menu', () => {
    const { view, actions } = list()
    view.render([group('deitu', [row('a', { task: '/w/deitu-a', terminals: ['pty-review-a-0'] }), row('b', { state: 'done' })])], shown())
    const [inTerminal, background] = view.element.querySelectorAll<HTMLElement>('.review-run-row')
    menuOf(inTerminal).find(item => item.dataset.testid === 'review-run-terminal')!.click()
    expect(actions.onOpenTerminal).toHaveBeenCalledWith(expect.objectContaining({ id: 'a' }))
    expect(menuOf(background).some(item => item.dataset.testid === 'review-run-terminal')).toBe(false)
  })

  it('opens the same menu on a right click, as a task row does', () => {
    const { view } = list()
    view.render([group('deitu', [row('a')])], shown())
    const item = view.element.querySelector<HTMLElement>('.review-run-row')!
    document.body.replaceChildren(view.element)
    item.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
    expect(document.querySelectorAll('.context-menu-item').length).toBeGreaterThan(0)
  })

  it('says so when there are none yet in any project', () => {
    const { view } = list()
    view.render([group('deitu', [])], shown())
    expect(view.element.textContent).toContain('Sin reviews todavía')
  })
})
