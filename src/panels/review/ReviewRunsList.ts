import { icon } from '../../ui/helpers/icons'
import { showContextMenu, type MenuItem } from '../../ui/contextMenu'
import { iconBtn } from '../tasks/tasksPanelHelpers'
import { reviewT } from './i18n'
import { runActivity, runFolder, type ReviewGroup, type ReviewGroupRow } from './reviewGroups'
import { isLive, runActions, runProgress, runTitle, terminalOf, type ReviewRunAction, type ReviewRunInfo } from './reviewRuns'

// The reviews in the sidebar as Tasks lists the tasks: a folding group per
// project with how many it has, and a row per review — what it reviews, the
// task folder it is done in, where it is, with whom, and what its agent is
// doing. Built from Tasks' own classes, so both lists look the same. Only
// paints: what each one is and what can be done to it is the daemon's.

export interface ReviewRunsListActions {
  onSelect: (run: ReviewRunInfo) => void
  onStop: (id: string) => void
  onRelaunch: (id: string) => void
  onDismiss: (id: string) => void
  /** Shows the terminal a review is done in, in its task's dock. */
  onOpenTerminal: (run: ReviewRunInfo) => void
  onToggleProject: (project: string) => void
}

export interface ReviewRunsShown {
  selectedId: string | null
  /** The projects folded. */
  collapsed: Set<string>
}

export interface ReviewRunsList {
  element: HTMLElement
  render: (groups: ReviewGroup[], shown: ReviewRunsShown) => void
}

const LABEL: Record<ReviewRunAction, () => string> = {
  stop: () => reviewT('stop'),
  relaunch: () => reviewT('runRelaunch'),
  dismiss: () => reviewT('runDismiss'),
}


function span(className: string, textContent: string): HTMLSpanElement {
  return Object.assign(document.createElement('span'), { className, textContent })
}

export function buildReviewRunsList(actions: ReviewRunsListActions): ReviewRunsList {
  const element = Object.assign(document.createElement('div'), { className: 'review-runs' })

  const act: Record<ReviewRunAction, (id: string) => void> = {
    stop: id => actions.onStop(id),
    relaunch: id => actions.onRelaunch(id),
    dismiss: id => actions.onDismiss(id),
  }

  // What can be done to a review, in its ⋮ menu as a task's actions are.
  const menuItems = (run: ReviewRunInfo): MenuItem[] => {
    const items: MenuItem[] = []
    if (terminalOf(run)) items.push({ label: reviewT('runOpenTerminal'), testId: 'review-run-terminal', onClick: () => actions.onOpenTerminal(run) })
    for (const action of runActions(run)) items.push({ label: LABEL[action](), testId: `review-run-${action}`, onClick: () => act[action](run.id) })
    return items
  }

  const badges = (run: ReviewGroupRow): HTMLElement => {
    const line = Object.assign(document.createElement('div'), { className: 'tasks-row-badges' })
    line.append(span(`tasks-badge review-run-progress review-run-progress--${run.state}`, runProgress(run)))
    const activity = runActivity(run)
    if (activity) line.append(span(`tasks-badge review-run-activity review-run-activity--${run.activity}`, activity))
    line.append(span('tasks-badge review-run-agents', run.agents))
    return line
  }

  const row = (run: ReviewGroupRow, selectedId: string | null): HTMLElement => {
    const item = Object.assign(document.createElement('div'), { className: 'tasks-row review-run-row' })
    item.classList.toggle('review-run-row--active', run.id === selectedId)
    item.classList.toggle('review-run-row--live', isLive(run))
    item.dataset.state = run.state
    item.title = run.error ?? runTitle(run)
    const dot = span(`tasks-run-dot ${isLive(run) ? 'docker-up' : ''}`, '')
    const left = Object.assign(document.createElement('div'), { className: 'tasks-row-left' })
    left.append(span('tasks-branch', runTitle(run)))
    const folder = runFolder(run)
    if (folder) left.append(Object.assign(span('tasks-path', folder), { title: run.task ?? '' }))
    left.append(badges(run))
    // Acting on a row is not showing it: the menu button keeps its click.
    const menuBtn = iconBtn('more', reviewT('runActions'), () => {
      const r = menuBtn.getBoundingClientRect()
      showContextMenu(r.right - 4, r.bottom, menuItems(run))
    })
    const buttons = Object.assign(document.createElement('div'), { className: 'tasks-actions' })
    buttons.append(menuBtn)
    item.append(dot, left, buttons)
    item.addEventListener('click', () => actions.onSelect(run))
    item.addEventListener('contextmenu', event => {
      event.preventDefault()
      showContextMenu(event.clientX, event.clientY, menuItems(run))
    })
    return item
  }

  const project = (group: ReviewGroup, shown: ReviewRunsShown): HTMLElement => {
    const folded = shown.collapsed.has(group.project)
    const wrap = Object.assign(document.createElement('div'), { className: 'tasks-project' })
    wrap.classList.toggle('collapsed', folded)
    const header = Object.assign(document.createElement('div'), { className: 'tasks-project-header' })
    const toggle = Object.assign(document.createElement('button'), { type: 'button', className: 'tasks-project-toggle' })
    toggle.setAttribute('aria-expanded', String(!folded))
    const chevron = Object.assign(document.createElement('span'), { className: 'tasks-project-chevron', innerHTML: icon('chevron-down') })
    toggle.append(chevron, span('tasks-project-name', group.name), span('tasks-project-count', String(group.rows.length)))
    toggle.addEventListener('click', () => actions.onToggleProject(group.project))
    header.append(toggle)
    const list = Object.assign(document.createElement('div'), { className: 'tasks-list' })
    list.append(...group.rows.map(run => row(run, shown.selectedId)))
    wrap.append(header, list)
    return wrap
  }

  const render = (groups: ReviewGroup[], shown: ReviewRunsShown): void => {
    // A project without reviews is still a place to launch one (from the
    // bottom of the panel), not a row of the list.
    const withReviews = groups.filter(group => group.rows.length > 0)
    if (!withReviews.length) {
      element.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-runs-empty', textContent: reviewT('runsEmpty') }))
      return
    }
    element.replaceChildren(...withReviews.map(group => project(group, shown)))
  }

  return { element, render }
}
