import { statusCategoryClass } from '../../core/jira/board'
import { t as i18nT } from '../../i18n'
import type { JiraIssue } from '../../generated/bindings/JiraIssue'
import type { LinkedIssue } from '../../generated/bindings/LinkedIssue'
import type { Relations } from '../../generated/bindings/Relations'

/** A related issue as the drawer opens it: what the relation knows of it. */
function asIssue(linked: LinkedIssue): JiraIssue {
  return {
    key: linked.key, summary: linked.summary, status: linked.status, statusId: '',
    statusCategory: linked.statusCategory, type: linked.type, assignee: '', assigneeId: '', assigneeAvatar: '',
  }
}

/** One related issue: what it is to this one, its key, summary and status. */
function relatedRow(relation: string, linked: LinkedIssue, open: (issue: JiraIssue) => void): HTMLElement {
  const row = document.createElement('button')
  row.className = 'jira-related-row'
  row.dataset.key = linked.key
  const parts: Array<[string, string]> = [
    ['jira-related-relation', relation],
    ['jira-key', linked.key],
    ['jira-related-summary', linked.summary],
    [`jira-status ${statusCategoryClass(linked.statusCategory)}`, linked.status],
  ]
  for (const [className, textContent] of parts) {
    if (!textContent) continue
    row.append(Object.assign(document.createElement('span'), { className, textContent }))
  }
  row.addEventListener('click', () => open(asIssue(linked)))
  return row
}

/** A titled run of related issues; nothing when it has none. */
function section(title: string, rows: Array<[string, LinkedIssue]>, open: (issue: JiraIssue) => void): HTMLElement[] {
  if (!rows.length) return []
  const heading = Object.assign(document.createElement('div'), { className: 'jira-detail-section-title', textContent: `${title} · ${rows.length}` })
  const list = document.createElement('div')
  list.className = 'jira-related-list'
  list.append(...rows.map(([relation, linked]) => relatedRow(relation, linked, open)))
  return [heading, list]
}

/** The issue's epic or parent, sub-tasks, linked issues and, for an epic, its
 * issues, as the core (`bento_jira::relations`) reads them. Each opens. */
export function renderRelations(relations: Relations, open: (issue: JiraIssue) => void): HTMLElement[] {
  const parent: Array<[string, LinkedIssue]> = relations.parent ? [['', relations.parent]] : []
  return [
    ...section(i18nT('jira.belongsTo'), parent, open),
    ...section(i18nT('jira.subtasks'), relations.subtasks.map(issue => ['', issue]), open),
    ...section(i18nT('jira.linkedIssues'), relations.links.map(link => [link.relation, link.issue]), open),
    ...section(i18nT('jira.epicIssues'), relations.children.map(issue => ['', issue]), open),
  ]
}
