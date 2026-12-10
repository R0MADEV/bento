import type { PlannedCommit } from '../../generated/bindings/PlannedCommit'
import type { RebaseAction } from '../../generated/bindings/RebaseAction'
import type { RebasePreview } from '../../generated/bindings/RebasePreview'
import type { RebaseWarning } from '../../generated/bindings/RebaseWarning'
import { taskT, type TaskMessageKey } from './i18n'

/** A commit of the plan as its row shows it. */
export type RebaseRow = PlannedCommit & { short: string; subject: string }

const ACTION_LINE: Record<RebaseAction, TaskMessageKey> = {
  pick: 'planPick', reword: 'planReword', edit: 'planEdit', squash: 'planSquash', fixup: 'planFixup', drop: 'planDrop',
}

/** Why the core would not run the plan, in the user's language; empty when it would. */
export function rebaseWarnings(rows: RebaseRow[], warnings: RebaseWarning[]): string {
  const said: string[] = []
  for (const warning of warnings) {
    if (warning.kind === 'dropsEverything') said.push(taskT('planDropsEverything'))
    else said.push(taskT('planNoTarget', { commit: shortOf(rows, warning.hash) }))
  }
  return said.join(' ')
}

export function buildRebasePlanPreview(rows: RebaseRow[], preview: RebasePreview): HTMLElement {
  const element = document.createElement('div')
  element.className = 'tasks-rebase-preview'
  element.dataset.testid = 'tasks-rebase-plan'
  element.append(
    Object.assign(document.createElement('strong'), { textContent: taskT('expectedResult', { count: preview.resulting }) }),
    Object.assign(document.createElement('span'), { textContent: taskT('previewStats', {
      combined: preview.combined, dropped: preview.dropped, edited: preview.edited,
    }) }),
  )
  const warnings = rebaseWarnings(rows, preview.warnings)
  if (warnings) element.appendChild(Object.assign(document.createElement('p'), {
    className: 'tasks-conflict-warning', textContent: warnings,
  }))
  const list = document.createElement('ol')
  rows.forEach((row, index) => {
    list.appendChild(Object.assign(document.createElement('li'), { textContent: planLine(rows, row, preview.targets[index]) }))
  })
  element.appendChild(list)
  return element
}

function planLine(rows: RebaseRow[], row: RebaseRow, target: string | null): string {
  const verb = ACTION_LINE[row.action]
  const goesIntoAnother = row.action === 'squash' || row.action === 'fixup'
  if (goesIntoAnother) {
    return taskT(verb, { commit: row.short, target: target ? shortOf(rows, target) : taskT('planNowhere') })
  }
  const title = row.action === 'reword' && row.newTitle ? row.newTitle : row.subject
  return taskT(verb, { commit: row.short, subject: title })
}

function shortOf(rows: RebaseRow[], hash: string): string {
  return rows.find(row => row.hash === hash)?.short ?? hash.slice(0, 7)
}
