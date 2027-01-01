import { invoke } from '@tauri-apps/api/core'
import { open as openUrl } from '@tauri-apps/plugin-shell'
import { confirm as askConfirm } from '@tauri-apps/plugin-dialog'
import type { Worktree } from '../../core/git/worktree'
import { applyFilter } from './tasksListView'
import { showContextMenu } from '../../ui/contextMenu'
import { statusCategoryClass } from '../../core/jira/board'
import { fetchTaskIssue, fetchTransitions, applyTransition } from './taskJiraClient'
import type { RecipeApplyResult } from '../../generated/bindings/RecipeApplyResult'
import type { RewritePreflight } from '../../core/git/gitTypes'
import { taskT } from './i18n'
import { AGENTS_SLOT } from './taskAgents'
import { badgeSlots, loadTaskBadges, paintBadges } from './taskRowBadges'
import { taskGit } from './taskGitClient'
import { showTaskPage } from './taskPage'
import { taskRowActions } from './TaskRowActions'
import type { TasksPanelCtx } from './tasksPanelContext'
import { requestReview } from '../../core/review/openRequests'
import {
  baseFor, isCurrentSelection, prepareTaskDevcontainer, recordOperation,
  repositoryFor, selectRow, selectWorktree, taskStateOf, } from './tasksPanelContext'
import { iconBtn, note, showDetail } from './tasksPanelHelpers'
import { showBackupHistory, showCommitLog, showCommitGraph, showOperationHistory, showPrDetails, showResetView, showSyncError } from './tasksDetailViews'
import { showChanges } from './tasksDiffView'
import { showInteractiveRebase, showRebasePaused } from './tasksRebaseView'
import { deleteWorktree, load } from './tasksLifecycle'
import { refreshTaskRow } from './taskRowRefresh'

// ---- list ----

// A list row: name, status, and every action that fits in
// it. It took up more than the rest of the list combined.

export function buildRow(ctx: TasksPanelCtx, wt: Worktree, isMain: boolean, changes: number, hasRunning: boolean): HTMLElement {
  const worktreeBase = baseFor(ctx, wt)
  // After an action on this task only: its row read again, the list kept on
  // screen; the whole list only when the task is gone from its repo.
  const refreshThisRow = (): void => {
    void refreshTaskRow(wt, {
      repo: repositoryFor(ctx, wt), base: worktreeBase, state: taskStateOf(ctx),
      lastStatuses: ctx.lastStatuses, lastRunningPaths: ctx.lastRunningPaths,
      redraw: () => applyFilter(ctx),
    }).then(done => { if (!done) void load(ctx) }, () => { void load(ctx) })
  }
  const row = document.createElement('div')
  row.className = 'tasks-row'
  row.dataset.testid = 'tasks-row'
  row.dataset.branch = wt.branch ?? ''
  row.dataset.path = wt.path
  row.tabIndex = 0
  row.setAttribute('role', 'button')
  row.setAttribute('aria-label', `${taskT('tasks')}: ${wt.branch ?? ''}, ${taskT('changes', { count: changes })}`)

  const runDot = document.createElement('span')
  runDot.className = `tasks-run-dot ${hasRunning ? 'docker-up' : ''}`
  runDot.title = hasRunning ? taskT('containersRunning') : taskT('noContainers')

  const issue = ctx.issueMap.get(wt.path) ?? null
  const ab = ctx.aheadBehindMap.get(wt.path)
  const pr = ctx.prStatusMap.get(wt.path) ?? null
  const backup = ctx.backupStatusMap.get(wt.path)
  const rebase = ctx.rebaseStatusMap.get(wt.path)
  const upstream = ctx.upstreamStatusMap.get(wt.path)

  const branchEl = Object.assign(document.createElement('span'), {
    className: 'tasks-branch',
    textContent: wt.branch ?? taskT('detached'),
  })
  if (isMain) branchEl.title = taskT('mainWorktree')

  const pathEl = Object.assign(document.createElement('span'), {
    className: 'tasks-path',
    textContent: wt.path.replace(/\/$/, '').split('/').slice(-2).join('/'),
    title: wt.path,
  })

  const left = document.createElement('div')
  left.className = 'tasks-row-left'

  if (issue) {
    const issueEl = document.createElement('div')
    issueEl.className = 'tasks-issue-line'
    const keyEl = Object.assign(document.createElement('span'), { className: 'tasks-issue-key', textContent: issue.key })
    const sepEl = Object.assign(document.createElement('span'), { className: 'tasks-issue-sep', textContent: ' · ' })
    const summaryEl = Object.assign(document.createElement('span'), { className: 'tasks-issue-summary', textContent: issue.summary })
    const chipEl = Object.assign(document.createElement('span'), {
      className: `jira-status ${statusCategoryClass(issue.statusCategory)}`,
      textContent: issue.statusName,
    })
    issueEl.append(keyEl, sepEl, summaryEl, chipEl)
    left.append(issueEl, branchEl, pathEl)
  } else {
    left.append(branchEl, pathEl)
  }

  // Which badges show is the shared rule's (`taskRowBadges`); the slots are
  // here so the row's clicks and flashes have something to hold on to.
  const slots = badgeSlots()
  const badge = slots.changes
  // The facts are the core's (`tasks.overview`); only the counts this window
  // refreshes itself after a commit are newer than them. Until the overview
  // is in, the row carries no badges rather than guessed ones.
  const coreFacts = ctx.factsMap.get(wt.path)
  if (coreFacts) {
    const facts = { ...coreFacts, changes, ahead: ab?.ahead ?? coreFacts.ahead, behind: ab?.behind ?? coreFacts.behind }
    void loadTaskBadges(facts).then(list => paintBadges(slots, list, { base: worktreeBase, pr, upstream, backup })).catch(() => {})
  }
  const recipeEl = document.createElement('span')
  if (!isMain) {
    void invoke<RecipeApplyResult | null>('devcontainer_recipe_status', {
      worktreePath: wt.path,
      devcontainerDir: ctx.panelStore.devcontainerDir(),
    }).then(recipe => {
      if (!recipe || !row.isConnected) return
      recipeEl.className = `tasks-recipe-badge${recipe.errors.length ? ' tasks-recipe-badge--error' : ''}`
      recipeEl.textContent = taskT('recipeBadge')
      recipeEl.title = taskT('recipeBadgeTitle', {
        project: recipe.projectKey,
        applied: recipe.applied.length,
        errors: recipe.errors.length,
        date: new Date(recipe.appliedAt * 1000).toLocaleString(),
      })
    }).catch(() => {})
  }

  const flashBadge = (text: string, cls: string, ms: number): void => {
    const prev = badge.textContent ?? ''
    const prevCls = badge.className
    badge.textContent = text.split('\n')[0]?.slice(0, 28) ?? ''
    badge.className = `tasks-badge ${cls}`
    setTimeout(() => { badge.textContent = prev; badge.className = prevCls }, ms)
  }

  // The pr and the paused rebase open their own views when clicked.
  if (pr) slots.pr.addEventListener('click', e => { e.stopPropagation(); openUrl(pr.url).catch(() => {}) })
  if (rebase?.active) slots.rebase.addEventListener('click', e => { e.stopPropagation(); selectRow(ctx, row); showRebasePaused(ctx, wt, rebase) })

  const runSync = async (mode: 'fetch' | 'merge' | 'rebase'): Promise<void> => {
    if (mode === 'rebase') {
      const preflight = await invoke<RewritePreflight | null>('git_rewrite_preflight', { path: wt.path, base: worktreeBase }).catch(() => null)
      if (preflight?.operation) {
        selectRow(ctx, row); showSyncError(ctx, 'rebase', taskT('operationInProgress', { operation: preflight.operation }), wt)
        return
      }
      if (preflight?.protectedBase) {
        const ok = await askConfirm(taskT('protectedBranchQuestion', { branch: preflight.branch }), { title: taskT('protectedBranchTitle'), kind: 'warning' })
        if (!ok) return
      }
    }
    const needsCleanTree = mode !== 'fetch'
    let autostash = false
    if (needsCleanTree) {
      const hasChanges = (await taskGit.safeStatus(wt.path)).total > 0
      if (hasChanges) {
        const doStash = await askConfirm(
          taskT('dirtySyncQuestion', { branch: wt.branch ?? '' }),
          { title: taskT('syncWithStash'), kind: 'warning' },
        )
        if (!doStash) return
        autostash = true
      }
    }
    flashBadge(taskT('syncing'), '', 60000)
    try {
      const out = await invoke<string>('git_sync', { path: wt.path, base: worktreeBase, mode, autostash })
      recordOperation(wt, mode, 'success', `origin/${worktreeBase}${out.trim() ? ` · ${out.trim()}` : ''}`)
      flashBadge(out.trim() || taskT('upToDate'), 'tasks-badge--ok', 3000)
      refreshThisRow()
    } catch (e) {
      recordOperation(wt, mode, 'error', String(e))
      flashBadge(taskT('syncError'), 'tasks-badge--error', 4000)
      selectRow(ctx, row)
      showSyncError(ctx, mode, String(e), wt)
    }
  }

  const openInJira = (): void => {
    if (!issue) return
    openUrl(issue.url).catch(() => {})
  }

  const changeJiraStatus = async (): Promise<void> => {
    if (!issue) return
    const transitions = await fetchTransitions(issue)
    if (transitions.length === 0) return
    const r = menuBtn.getBoundingClientRect()
    showContextMenu(r.right - 4, r.bottom, transitions.map(t => ({
      label: t.name,
      onClick: async () => {
        await applyTransition(issue, t.id).catch(() => {})
        const updated = await fetchTaskIssue(wt.branch)
        ctx.issueMap.set(wt.path, updated)
        void applyFilter(ctx)
      },
    })))
  }

  const copyBranch = (): void => { navigator.clipboard.writeText(wt.branch ?? '').catch(() => {}) }

  const pushBranch = async (): Promise<void> => {
    if (upstream?.state === 'behind') {
      const fetch = await askConfirm(
        taskT('remoteAheadQuestion', { count: upstream.behind }),
        { title: taskT('remoteAheadTitle'), kind: 'warning' },
      )
      if (fetch) runSync('fetch')
      return
    }
    if (upstream?.state === 'diverged') {
      const force = await askConfirm(
        taskT('divergedQuestion', { upstream: upstream.name ?? 'origin', local: upstream.ahead, remote: upstream.behind }),
        { title: taskT('rewrittenHistoryTitle'), kind: 'warning' },
      )
      if (!force) return
      flashBadge(taskT('pushingLease'), '', 60000)
      try {
        await invoke('git_push', { path: wt.path, forceWithLease: true })
        recordOperation(wt, 'push --force-with-lease', 'success', upstream.name ?? 'origin')
        flashBadge(taskT('leaseOk'), 'tasks-badge--ok', 3500)
        refreshThisRow()
      } catch (e) {
        recordOperation(wt, 'push --force-with-lease', 'error', String(e))
        flashBadge(taskT('pushRejected'), 'tasks-badge--error', 4000)
        selectRow(ctx, row); showSyncError(ctx, 'push --force-with-lease', String(e), wt)
      }
      return
    }
    flashBadge(taskT('pushing'), '', 60000)
    try {
      await invoke('git_push', { path: wt.path })
      recordOperation(wt, 'push', 'success', upstream?.name ?? 'origin')
      flashBadge(taskT('pushOk'), 'tasks-badge--ok', 3000)
      refreshThisRow()
    } catch (e) {
      const message = String(e)
      if (/non-fast-forward|rejected|fetch first/i.test(message)) {
        const force = await askConfirm(
          taskT('safePushQuestion'),
          { title: taskT('safePushTitle'), kind: 'warning' },
        )
        if (force) {
          try {
            await invoke('git_push', { path: wt.path, forceWithLease: true })
            recordOperation(wt, 'push --force-with-lease', 'success', upstream?.name ?? 'origin')
            flashBadge(taskT('leaseOk'), 'tasks-badge--ok', 3500)
            refreshThisRow()
            return
          } catch (forceError) {
            recordOperation(wt, 'push --force-with-lease', 'error', String(forceError))
            flashBadge(taskT('pushRejected'), 'tasks-badge--error', 4000)
            selectRow(ctx, row)
            showSyncError(ctx, 'push --force-with-lease', String(forceError), wt)
            return
          }
        }
      }
      recordOperation(wt, 'push', 'error', message)
      flashBadge(taskT('pushError'), 'tasks-badge--error', 4000)
      selectRow(ctx, row)
      showSyncError(ctx, 'push', message, wt)
    }
  }

  const restoreBackup = async (): Promise<void> => {
    if (!backup?.available || !backup.different) return
    const ok = await askConfirm(
      taskT('restoreQuestion', { short: backup.short ?? '', subject: backup.subject ?? '' }),
      { title: taskT('undoRewrite'), kind: 'warning' },
    )
    if (!ok) return
    try {
      await invoke('git_restore_backup', { path: wt.path })
      recordOperation(wt, taskT('restoringBackup'), 'success', backup.short ?? '')
      flashBadge(taskT('restoredHistory'), 'tasks-badge--ok', 3500)
      await load(ctx)
      void showChanges(ctx, wt)
    } catch (e) {
      recordOperation(wt, taskT('restoringBackup'), 'error', String(e))
      selectRow(ctx, row)
      showSyncError(ctx, taskT('restoringBackup'), String(e), wt)
    }
  }

  const createPR = async (): Promise<void> => {
    flashBadge(taskT('creatingPr'), '', 60000)
    try {
      const result = await invoke<string>('git_create_pr', { path: wt.path, base: worktreeBase })
      flashBadge(taskT('prCreated'), 'tasks-badge--ok', 3000)
      if (result.startsWith('http')) openUrl(result).catch(() => {})
      refreshThisRow()
    } catch (e) {
      flashBadge(taskT('prCreateError'), 'tasks-badge--error', 4000)
      selectRow(ctx, row)
      showSyncError(ctx, 'PR', String(e), wt)
    }
  }

  const renameTask = async (): Promise<void> => {
    const current = wt.branch ?? ''

    const newName = window.prompt(taskT('renamePrompt', { current }), current)
    if (!newName || newName === current) return
    try {
      await invoke('git_branch_rename', { path: wt.path, newName })
      void load(ctx)
    } catch (e) {
      await askConfirm(String(e), { title: taskT('renameError'), kind: 'error' })
    }
  }

  const ahead = ab?.ahead ?? 0
  const hasPr = !!pr && (pr.state === 'OPEN' || pr.state === 'DRAFT')

  const menuItems = () => taskRowActions({
    worktree: wt, row, isMain, baseBranch: worktreeBase, ahead, hasPr, issue: !!issue, pr, backup, rebase,
    selectRow: r => selectRow(ctx, r), showRebasePaused: (worktree, status) => showRebasePaused(ctx, worktree, status),
    showChanges: worktree => void showChanges(ctx, worktree), showHistory: worktree => void showCommitLog(ctx, worktree), showGraph: worktree => void showCommitGraph(ctx, worktree),
    showInteractiveRebase: worktree => void showInteractiveRebase(ctx, worktree), showTerminal: worktree => ctx.revealTerminal(worktree), showPrDetails: (worktree, status) => showPrDetails(ctx, worktree, status), showReset: worktree => showResetView(ctx, worktree),
    showBackups: worktree => void showBackupHistory(ctx, worktree), showOperations: worktree => void showOperationHistory(ctx, worktree),
    isolateDocker: wt => { void ctx.dockerView.isolate(wt) },
    prepareDevcontainer: wt => { if (ctx.repoPath) void prepareTaskDevcontainer(ctx, wt).then(ok => { if (!ok) showDetail(ctx, note(taskT('noDevcontainer'), 'db-detail-hint')) }) },
    runSync, copyBranch, openJira: openInJira, openWeb: () => { selectWorktree(ctx, row, wt); void showTaskPage(ctx, wt) },
    changeJiraStatus, push: pushBranch, createPr: createPR, restoreBackup, rename: renameTask,
    deleteTask: () => void deleteWorktree(ctx, wt), setBase: branch => { ctx.baseBranch = branch; ctx.panelStore.setBase(branch) }, reload: () => void load(ctx),
    sendToReview: () => requestReview({ project: repositoryFor(ctx, wt), branch: wt.branch ?? '' }),
  })

  const menuBtn = iconBtn('more', taskT('actions'), () => {
    // iconBtn stops propagation, so opening the row menu must explicitly
    // count as user interaction. Otherwise a slow startup enrichment can
    // still "restore" the saved task after an action (for example Backups)
    // has navigated elsewhere and replace that newly opened detail.
    selectWorktree(ctx, row, wt)
    const r = menuBtn.getBoundingClientRect()
    showContextMenu(r.right - 4, r.bottom, menuItems())
  })
  menuBtn.dataset.testid = 'tasks-actions'
  // Its environment in Bento's browser, right in the detail (also in the menu).
  const webBtn = iconBtn('globe', taskT('openWeb'), () => {
    selectWorktree(ctx, row, wt)
    void showTaskPage(ctx, wt)
  })
  webBtn.dataset.testid = 'tasks-open-web'
  const actions = document.createElement('div')
  actions.className = 'tasks-actions'
  actions.append(webBtn, menuBtn)

  row.addEventListener('click', async () => {
    const version = selectWorktree(ctx, row, wt)
    if (rebase?.active) { showRebasePaused(ctx, wt, rebase); return }
    // Devcontainer tasks show their URLs (cheap read); anything else shows the diff.
    const hasDevcontainerUrls = !isMain && await ctx.dockerView.showDevcontainerUrls(wt, ctx.panelStore.devcontainerDir() ?? undefined, () => isCurrentSelection(ctx, version, wt))
    if (!isCurrentSelection(ctx, version, wt)) return
    if (hasDevcontainerUrls) return
    void showChanges(ctx, wt)
  })
  row.addEventListener('keydown', e => {
    if (e.key !== 'Enter' && e.key !== ' ') return
    e.preventDefault(); row.click()
  })
  row.addEventListener('contextmenu', e => {
    e.preventDefault()
    selectWorktree(ctx, row, wt)
    showContextMenu(e.clientX, e.clientY, menuItems())
  })
  // Badges wrap onto their own line under the name/path so the branch name
  // always predominates and never gets crowded out. Empty ones are hidden by CSS.
  const badges = document.createElement('div')
  badges.className = 'tasks-row-badges'
  // The task's agents: the panel fills every row's slot on its refresh.
  const agentsEl = document.createElement('span')
  agentsEl.className = AGENTS_SLOT
  agentsEl.dataset.path = wt.path
  agentsEl.addEventListener('click', e => { e.stopPropagation(); ctx.revealTerminal(wt) })
  badges.append(agentsEl, slots.aheadBehind, slots.pr, slots.rebase, slots.upstream, slots.backup, recipeEl, slots.changes)
  left.appendChild(badges)

  // Row: status dot · name/path/badges column · always-visible actions menu.
  row.append(runDot, left, actions)
  return row
}

// Single create form for the whole panel: a repo selector (only when several
// repos are open) + task name. Replaces the per-project forms.
