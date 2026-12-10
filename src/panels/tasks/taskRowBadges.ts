import { invoke } from '@tauri-apps/api/core'
import type { TaskBadge } from '../../generated/bindings/TaskBadge'
import type { TaskFacts } from '../../generated/bindings/TaskFacts'
import type { PrStatus, UpstreamStatus } from '../../core/git/gitTypes'
import { taskT } from './i18n'

// Which badges a task's row carries is the shared rule's
// (`bento_review::task_badges`, which the CLI applies too); this only words
// them and paints them into the row's slots, the way the list always has.
export function loadTaskBadges(facts: TaskFacts): Promise<TaskBadge[]> {
  return invoke<TaskBadge[]>('task_badges', { facts })
}

// One element per kind of badge, in the order the row shows them. A slot the
// rule does not name stays empty, and CSS hides an empty one.
export interface BadgeSlots {
  aheadBehind: HTMLElement
  pr: HTMLElement
  rebase: HTMLElement
  upstream: HTMLElement
  backup: HTMLElement
  changes: HTMLElement
}

export function badgeSlots(): BadgeSlots {
  const slot = (): HTMLElement => document.createElement('span')
  return { aheadBehind: slot(), pr: slot(), rebase: slot(), upstream: slot(), backup: slot(), changes: slot() }
}

// What the tooltips say, which the rule does not carry.
export interface BadgeDetails {
  base: string
  pr?: PrStatus | null
  upstream?: Pick<UpstreamStatus, 'ahead' | 'behind'> | null
  backup?: { short?: string | null; subject?: string | null } | null
}

const PR_STATE_CLASS: Record<string, string> = { OPEN: 'tasks-pr-open', DRAFT: 'tasks-pr-draft', MERGED: 'tasks-pr-merged', CLOSED: 'tasks-pr-closed' }

export function paintBadges(slots: BadgeSlots, badges: TaskBadge[], details: BadgeDetails): void {
  for (const slot of Object.values(slots)) { slot.className = ''; slot.textContent = ''; slot.title = '' }
  for (const badge of badges) paintBadge(slots, badge, details)
}

function paintBadge(slots: BadgeSlots, badge: TaskBadge, details: BadgeDetails): void {
  switch (badge.kind) {
    case 'aheadBehind': {
      // Orange when behind: that is the one that asks for a sync.
      slots.aheadBehind.className = `tasks-ahead-behind${badge.behind > 0 ? ' tasks-behind' : ''}`
      slots.aheadBehind.textContent = [badge.ahead > 0 ? `↑${badge.ahead}` : '', badge.behind > 0 ? `↓${badge.behind}` : ''].filter(Boolean).join(' ')
      slots.aheadBehind.title = taskT('aheadBehindTitle', { ahead: badge.ahead, behind: badge.behind, branch: details.base })
      return
    }
    case 'pr': return paintPr(slots.pr, badge, details.pr)
    case 'rebase': {
      slots.rebase.className = 'tasks-rebase-badge'
      slots.rebase.textContent = badge.total ? taskT('rebaseProgress', { current: badge.current ?? 0, total: badge.total }) : taskT('pausedRebase')
      slots.rebase.title = taskT('resumeRebaseHint')
      return
    }
    case 'rewrittenHistory': {
      slots.upstream.className = 'tasks-upstream-badge tasks-upstream-badge--diverged'
      slots.upstream.textContent = taskT('rewrittenHistory')
      slots.upstream.title = taskT('localRemoteCommits', { local: details.upstream?.ahead ?? 0, remote: details.upstream?.behind ?? 0 })
      return
    }
    case 'remoteAhead': {
      slots.upstream.className = 'tasks-upstream-badge tasks-upstream-badge--behind'
      slots.upstream.textContent = taskT('remoteAhead', { count: badge.count })
      return
    }
    case 'unpublished': {
      slots.upstream.className = 'tasks-upstream-badge'
      slots.upstream.textContent = taskT('unpublished')
      return
    }
    case 'backup': {
      slots.backup.className = 'tasks-backup-badge'
      slots.backup.textContent = taskT('backupBadge')
      slots.backup.title = `${details.backup?.short ?? ''} ${details.backup?.subject ?? ''}`.trim()
      return
    }
    case 'changes': {
      slots.changes.className = 'tasks-badge tasks-badge--dirty'
      slots.changes.textContent = taskT('changes', { count: badge.count })
      return
    }
    case 'clean': {
      slots.changes.className = 'tasks-badge'
      slots.changes.textContent = taskT('clean')
    }
  }
}

// The badge's own text, by what the core headlines (`PrHeadline`).
function prBadgeText(badge: Extract<TaskBadge, { kind: 'pr' }>, label: Record<string, string>): string {
  if (badge.headline === 'failed') return taskT('failedChecks', { count: badge.failed })
  if (badge.headline === 'pending') return taskT('pendingChecks', { count: badge.pending })
  return label[badge.state] ?? taskT('openPrShort')
}

const REVIEW_SIGNAL: Record<string, Parameters<typeof taskT>[0]> = {
  APPROVED: 'approved',
  CHANGES_REQUESTED: 'changesRequested',
  REVIEW_REQUIRED: 'reviewPending',
}

// Where the PR's review stands, for the tooltip; nothing when there is no decision.
function reviewSignal(decision?: string | null): string {
  const key = decision ? REVIEW_SIGNAL[decision] : undefined
  if (!key) return ''
  return taskT(key)
}

// How the PR's checks stand, for the tooltip; nothing when it has none.
function checksSignal(badge: Extract<TaskBadge, { kind: 'pr' }>, pr: PrStatus): string {
  if (badge.failed) return taskT('failingChecks', { count: badge.failed })
  if (badge.pending) return taskT('checksPending', { count: badge.pending })
  if (pr.checks.total) return taskT('checksPassed')
  return ''
}

function paintPr(slot: HTMLElement, badge: Extract<TaskBadge, { kind: 'pr' }>, pr?: PrStatus | null): void {
  const label: Record<string, string> = { OPEN: taskT('openPrShort'), DRAFT: taskT('draftPrShort'), MERGED: taskT('mergedPrShort'), CLOSED: taskT('closedPr') }
  slot.className = `tasks-pr-badge ${PR_STATE_CLASS[badge.state] ?? ''}${badge.attention ? ' tasks-pr-checks-failed' : ''}`
  slot.textContent = prBadgeText(badge, label)
  if (!pr) return
  const signals = [
    pr.baseRefName ? `base: ${pr.baseRefName}` : '',
    pr.mergeable === 'CONFLICTING' ? taskT('baseConflicts') : '',
    reviewSignal(pr.reviewDecision),
    checksSignal(badge, pr),
  ].filter(Boolean)
  slot.title = `${pr.title}${signals.length ? ` · ${signals.join(' · ')}` : ''}`
}
