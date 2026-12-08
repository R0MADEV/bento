import { invoke } from '@tauri-apps/api/core'
import type { TaskIssue } from '../../generated/bindings/TaskIssue'
import type { JiraTransition } from '../../generated/bindings/JiraTransition'

export type { TaskIssue, JiraTransition }

/** The issue a task's branch names, from whichever Jira account knows it. */
export async function fetchTaskIssue(branch: string | null | undefined): Promise<TaskIssue | null> {
  if (!branch) return null
  return invoke<TaskIssue | null>('jira_task_issue', { branch }).catch(() => null)
}

/** The transitions leading away from the issue's current status. */
export function fetchTransitions(issue: TaskIssue): Promise<JiraTransition[]> {
  return invoke<JiraTransition[]>('jira_transitions', { accountId: issue.accountId, key: issue.key, currentStatus: issue.statusName })
    .catch(() => [])
}

export function applyTransition(issue: TaskIssue, transitionId: string): Promise<void> {
  return invoke('jira_apply_transition', { accountId: issue.accountId, key: issue.key, transitionId })
}
