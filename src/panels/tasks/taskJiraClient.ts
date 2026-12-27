import { invoke } from '@tauri-apps/api/core'
import type { TaskIssue } from '../../generated/bindings/TaskIssue'
import type { JiraTransition } from '../../generated/bindings/JiraTransition'

export type { TaskIssue, JiraTransition }

// Every reload of the Tasks list (after a commit, a delete, a rebase) asked
// Jira again for every branch: an answer is kept for a minute, and callers
// asking at the same time share one lookup. A failed lookup is not kept.
const ISSUE_KEPT_MS = 60_000
const issuesKept = new Map<string, { at: number; issue: Promise<TaskIssue | null> }>()

/** Forgets the issues kept, so the next lookups ask Jira again. */
export function forgetTaskIssues(): void {
  issuesKept.clear()
}

/** The issue a task's branch names, from whichever Jira account knows it. */
export async function fetchTaskIssue(branch: string | null | undefined): Promise<TaskIssue | null> {
  if (!branch) return null
  const kept = issuesKept.get(branch)
  if (kept && Date.now() - kept.at < ISSUE_KEPT_MS) return kept.issue
  const issue = invoke<TaskIssue | null>('jira_task_issue', { branch })
  issuesKept.set(branch, { at: Date.now(), issue })
  return issue.catch(() => {
    issuesKept.delete(branch)
    return null
  })
}

/** The transitions leading away from the issue's current status. */
export function fetchTransitions(issue: TaskIssue): Promise<JiraTransition[]> {
  return invoke<JiraTransition[]>('jira_transitions', { accountId: issue.accountId, key: issue.key, currentStatus: issue.statusName })
    .catch(() => [])
}

export function applyTransition(issue: TaskIssue, transitionId: string): Promise<void> {
  return invoke('jira_apply_transition', { accountId: issue.accountId, key: issue.key, transitionId })
}
