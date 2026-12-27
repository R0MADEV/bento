import { invoke } from '@tauri-apps/api/core'
import { confirm as askConfirm } from '@tauri-apps/plugin-dialog'
import type { Worktree } from '../../core/git/worktree'
import { buildSelectedPatch } from './taskPatch'
import type { RebaseStatus, RewritePreflight } from '../../core/git/gitTypes'
import { taskT } from './i18n'
import { buildChangesFileView, RERENDER_DIFF_EVENT } from './ChangesFileView'
import { buildCommitFileList, renderPatchHtml, renderSplitRowsHtml } from './TaskCodeView'
import { loadWorktreeChanges, type WorktreeChange } from '../../core/git/worktreeChanges'
import { loadSplitRows } from '../../core/git/splitDiff'
import { taskGit } from './taskGitClient'
import { buildIncomingChangesView } from './IncomingChangesView'
import { loadPatchFiles } from '../../core/git/diffStats'
import type { TasksPanelCtx } from './tasksPanelContext'
import { baseFor, disposeDetail, recordOperation, setDetailLifecycle, stopDiffRefresh } from './tasksPanelContext'
import { buildSubHead, iconBtn, note, showDetail } from './tasksPanelHelpers'
import { showRebasePaused } from './tasksRebaseView'
import { load } from './tasksLifecycle'
import { applyFilter } from './tasksListView'
import { isPicking, swapKeepingPlace } from './diffRedraw'

// ---- detail: task/project settings ----

// A task's changes view: the diff, committing from there and the
// fixup picker. It's the screen where most time is spent, and on its own
// it took up more than all the other detail views combined.

export async function showChanges(ctx: TasksPanelCtx, wt: Worktree): Promise<void> {
  stopDiffRefresh(ctx)
  disposeDetail(ctx)
  const requestVersion = ++ctx.detailVersion
  showDetail(ctx, note(taskT('loadingChanges'), 'db-detail-loading'))
  try {
    const [raw, statusRaw, rebaseStatus] = await Promise.all([
      invoke<string>('git_diff', { path: wt.path }),
      taskGit.safeStatus(wt.path),
      invoke<RebaseStatus>('git_rebase_status', { path: wt.path }).catch(() => ({ active: false })),
    ])
    if (requestVersion !== ctx.detailVersion) return
    const rebaseActive = rebaseStatus.active
    const files = await loadWorktreeChanges(raw, statusRaw.raw)
    if (requestVersion !== ctx.detailVersion) return
    showDetail(ctx, buildDiffView(ctx, raw, wt, { files, rebaseActive }))
    // Auto-refresh: re-fetch diff every 5 s and update if content changed
    let lastSnapshot = `${statusRaw.raw}\0${raw}`
    const refreshChanges = async (): Promise<void> => {
      const [newRaw, newStatus] = await Promise.all([
        invoke<string>('git_diff', { path: wt.path }).catch(() => null),
        taskGit.safeStatus(wt.path),
      ])
      if (requestVersion !== ctx.detailVersion) return
      const snapshot = `${newStatus.raw}\0${newRaw ?? ''}`
      if (newRaw !== null && snapshot !== lastSnapshot) {
        const draft = ctx.detailPane.querySelector<HTMLInputElement>('[data-testid="tasks-commit-message"]')
        // Replacing the entire diff also replaces the commit controls. Keep
        // the current DOM stable while the user (or WebDriver) is editing so
        // their text and the button they are about to activate cannot become
        // stale underneath them. Once editing ends, the pending snapshot is
        // intentionally retried on the next interval.
        if (draft && (draft.value.length > 0 || document.activeElement === draft)) return
        if (isPicking(ctx.detailPane)) return
        lastSnapshot = snapshot
        const files = await loadWorktreeChanges(newRaw, newStatus.raw).catch(() => null)
        if (!files || requestVersion !== ctx.detailVersion) return
        swapKeepingPlace(ctx.detailPane, buildDiffView(ctx, newRaw, wt, { files, rebaseActive }))
      }
    }
    const startDiffRefresh = (): void => {
      stopDiffRefresh(ctx)
      if (requestVersion !== ctx.detailVersion) return
      ctx.diffRefreshInterval = setInterval(() => { void refreshChanges() }, 5000)
    }
    startDiffRefresh()
    setDetailLifecycle(ctx, {
      pause: () => stopDiffRefresh(ctx),
      resume: () => { void refreshChanges(); startDiffRefresh() },
      dispose: () => stopDiffRefresh(ctx),
    })
  } catch (e) { showDetail(ctx, note(String(e), 'db-detail-error')) }
}

// Unified or split (old | new) diff, remembered across views and restarts.
const DIFF_LAYOUT_KEY = 'bento.tasks.diffLayout'
const isSplitLayout = (): boolean => localStorage.getItem(DIFF_LAYOUT_KEY) === 'split'
// Split rows come from the backend; without them the patch still shows, unified.
const renderLayoutPatch = async (raw: string, fileName: string): Promise<string> => {
  if (!isSplitLayout()) return renderPatchHtml(raw)
  return loadSplitRows(raw).then(rows => renderSplitRowsHtml(rows, fileName), () => renderPatchHtml(raw))
}

function buildLayoutToggle(wrap: HTMLElement): HTMLElement {
  const btn = iconBtn('diff', '', () => {
    localStorage.setItem(DIFF_LAYOUT_KEY, isSplitLayout() ? 'unified' : 'split')
    sync()
    wrap.querySelectorAll('.tasks-diff-file').forEach(file => file.dispatchEvent(new Event(RERENDER_DIFF_EVENT)))
  })
  const sync = (): void => {
    const split = isSplitLayout()
    btn.title = taskT(split ? 'unifiedView' : 'splitView')
    btn.setAttribute('aria-pressed', String(split))
    btn.classList.toggle('docker-action--active', split)
  }
  sync()
  const bar = document.createElement('div')
  bar.className = 'tasks-diff-toolbar'
  bar.append(btn)
  return bar
}

export function buildDiffView(ctx: TasksPanelCtx, raw: string, wt: Worktree, opts: { initMessage?: string; initAmend?: boolean; files?: WorktreeChange[]; rebaseActive?: boolean } = {}): HTMLElement {
  const wrap = document.createElement('div')
  wrap.className = 'tasks-diff'

  // Track which files are checked for partial staging
  const checkedFiles = new Set<string>()
  const selectedHunks = new Map<string, Set<number>>()

  // ---- commit bar ----
  const commitBar = document.createElement('div')
  commitBar.className = 'tasks-commit-bar'

  const msgInput = Object.assign(document.createElement('input'), {
    className: 'tasks-commit-msg',
    type: 'text',
    placeholder: taskT('commitMessage'),
    value: opts.initMessage ?? '',
  })
  msgInput.dataset.testid = 'tasks-commit-message'

  const amendToggle = Object.assign(document.createElement('button'), {
    className: 'tasks-amend-btn',
    title: taskT('amendHint'),
    textContent: taskT('amend'),
  })
  let doAmend = opts.initAmend ?? false
  amendToggle.classList.toggle('tasks-amend-btn--active', doAmend)
  if (doAmend) msgInput.placeholder = taskT('keepMessage')
  amendToggle.addEventListener('click', () => {
    doAmend = !doAmend
    amendToggle.classList.toggle('tasks-amend-btn--active', doAmend)
    msgInput.placeholder = doAmend ? taskT('keepMessage') : taskT('commitMessage')
    commitBtn.textContent = doAmend ? taskT('amendCommit') : taskT('commit')
  })

  const commitBtn = Object.assign(document.createElement('button'), {
    className: 'tasks-commit-btn',
    textContent: taskT('commit'),
  })
  commitBtn.dataset.testid = 'tasks-commit'
  const fixupBtn = Object.assign(document.createElement('button'), {
    className: 'tasks-amend-btn',
    title: taskT('addToPreviousHint'),
    textContent: taskT('fixupInto'),
    disabled: !raw.trim(),
  })
  fixupBtn.addEventListener('click', async () => {
    const selectedPatch = await buildSelectedPatch(raw, checkedFiles, selectedHunks)
    void showFixupPicker(ctx, wt, undefined, selectedPatch || raw, selectedPatch || undefined)
  })

  const showCommitStatus = (text: string, isError = false): void => {
    const el = Object.assign(document.createElement('span'), {
      className: isError ? 'tasks-commit-err' : 'tasks-commit-ok',
      textContent: text,
    })
    commitBar.appendChild(el)
    setTimeout(() => el.remove(), isError ? 5000 : 3000)
  }

  commitBtn.addEventListener('click', async () => {
    const msg = msgInput.value.trim()
    if (!doAmend && !msg) { msgInput.focus(); return }
    commitBtn.disabled = true
    amendToggle.disabled = true
    fixupBtn.disabled = true
    commitBtn.textContent = '…'
    try {
      const selectedPatch = await buildSelectedPatch(raw, checkedFiles, selectedHunks)
      await invoke('git_commit', { path: wt.path, message: msg, amend: doAmend || undefined, patch: selectedPatch || undefined })
      recordOperation(wt, doAmend ? 'commit --amend' : 'commit', 'success', msg || taskT('keptMessage'))
      const wasAmend = doAmend
      msgInput.value = ''
      doAmend = false
      amendToggle.classList.remove('tasks-amend-btn--active')
      commitBtn.textContent = taskT('commit')
      // The diff, the status and the counts are independent: asked together,
      // and the row's badge uses the status already read for the diff.
      const [newRaw, newStatus, aheadBehind] = await Promise.all([
        invoke<string>('git_diff', { path: wt.path }),
        taskGit.safeStatus(wt.path),
        taskGit.aheadBehind(wt.path, baseFor(ctx, wt)),
      ])
      const files = await loadWorktreeChanges(newRaw, newStatus.raw)
      showDetail(ctx, buildDiffView(ctx, newRaw, wt, { files, rebaseActive: opts.rebaseActive }))
      showCommitStatus(wasAmend ? taskT('commitAmended') : taskT('commitCreated'))
      ctx.lastStatuses.set(wt.path, newStatus.total)
      ctx.aheadBehindMap.set(wt.path, aheadBehind)
      void applyFilter(ctx)
    } catch (e) {
      recordOperation(wt, doAmend ? 'commit --amend' : 'commit', 'error', String(e))
      commitBtn.textContent = doAmend ? taskT('amendCommit') : taskT('commit')
      commitBtn.disabled = false
      amendToggle.disabled = false
      fixupBtn.disabled = false
      showCommitStatus(String(e).slice(0, 120), true)
    }
  })

  commitBar.append(msgInput, amendToggle, fixupBtn, commitBtn)

  if (opts.rebaseActive) wrap.appendChild(note(
    taskT('pausedCommitHint'),
    'tasks-rebase-hint tasks-conflict-warning',
  ))

  if (!raw.trim()) {
    wrap.append(commitBar, note(taskT('noChanges'), 'db-detail-hint'))
    return wrap
  }

  wrap.appendChild(buildLayoutToggle(wrap))

  for (const file of opts.files ?? []) {
    wrap.appendChild(buildChangesFileView({ file, checkedFiles, selectedHunks, renderPatch: renderLayoutPatch }))
  }

  wrap.appendChild(commitBar)
  return wrap
}

// ---- detail: choose an existing commit for fixup ----

export async function showFixupPicker(ctx: TasksPanelCtx, wt: Worktree, files: string[] | undefined, incomingDiff: string, selectedPatch?: string): Promise<void> {
  stopDiffRefresh(ctx)
  disposeDetail(ctx)
  showDetail(ctx, note(taskT('loadingCommits'), 'db-detail-loading'))
  try {
    const worktreeBase = baseFor(ctx, wt)
    const entries = await taskGit.rebaseLog(wt.path, worktreeBase)
    if (entries.length === 0) {
      showDetail(ctx, note(taskT('noOwnCommits', { base: worktreeBase }), 'db-detail-hint'))
      return
    }

    // Which commit fits best is decided by `bento_review::recommend`: it combines
    // file overlap, blame and history in a single query.
    // The incoming files are cut while the targets are worked out.
    const [enriched, incomingPatch] = await Promise.all([
      taskGit.fixupTargets(wt.path, worktreeBase, incomingDiff, files),
      loadPatchFiles(incomingDiff).catch(() => []),
    ])
    const incomingFiles = new Set(files)
    if (!files) {
      for (const target of enriched) {
        for (const file of target.overlap) incomingFiles.add(file)
      }
    }

    const wrap = document.createElement('div')
    wrap.className = 'tasks-fixup-wrap'
    wrap.append(buildSubHead(taskT('addChangesTitle'), () => void showChanges(ctx, wt)))
    wrap.appendChild(Object.assign(document.createElement('p'), {
      className: 'tasks-rebase-hint',
      textContent: selectedPatch
        ? taskT('incomingSelection', { count: incomingFiles.size })
        : files?.length
          ? taskT('incomingFiles', { count: files.length })
          : taskT('incomingAll'),
    }))
    wrap.appendChild(buildIncomingChangesView(incomingPatch, files, note))

    const list = document.createElement('div')
    list.className = 'tasks-fixup-list'
    for (const { entry, files: commitFiles, overlap, history, historyFiles, blame, blameFiles } of enriched) {
      const item = document.createElement('div')
      item.className = `tasks-fixup-item${overlap.length || history || blame ? ' tasks-fixup-item--match' : ''}`
      const header = document.createElement('div')
      header.className = 'tasks-fixup-header'
      const filesEl = document.createElement('div')
      filesEl.className = 'tasks-commit-files hidden'
      const expandBtn = iconBtn('chevron-down', taskT('viewCommitCode'), async () => {
        const opening = filesEl.classList.contains('hidden')
        filesEl.classList.toggle('hidden', !opening)
        if (!opening || filesEl.childElementCount > 0) return
        filesEl.replaceChildren(...buildCommitFileList(
          commitFiles,
          file => invoke<string>('git_show_commit_diff', { path: wt.path, hash: entry.hash, file }),
          file => invoke<string>('git_show_file', { path: wt.path, hash: entry.hash, file }),
        ))
      })
      expandBtn.className = 'tasks-expand-btn'
      const chooseBtn = Object.assign(document.createElement('button'), {
        className: 'tasks-commit-btn',
        textContent: taskT('addHere'),
      })
      const statusEl = Object.assign(document.createElement('span'), { className: 'tasks-rebase-status-msg' })
      chooseBtn.addEventListener('click', async () => {
        const preflight = await invoke<RewritePreflight | null>('git_rewrite_preflight', { path: wt.path, base: worktreeBase }).catch(() => null)
        if (preflight?.operation) {
          statusEl.textContent = taskT('operationInProgress', { operation: preflight.operation })
          return
        }
        const publishedWarning = preflight?.publishedCommits
          ? taskT('publishedFixup', { count: preflight.publishedCommits }) : ''
        const ok = await askConfirm(
          taskT('fixupPreview', { count: incomingFiles.size, target: `${entry.short} ${entry.subject}`, matches: overlap.length ? overlap.join(', ') : taskT('none'), blame: blame || taskT('none'), history: history ? historyFiles.join(', ') : taskT('none'), published: publishedWarning }),
          { title: taskT('applyFixup'), kind: 'warning' },
        )
        if (!ok) return
        list.querySelectorAll('button').forEach(button => { button.disabled = true })
        statusEl.textContent = taskT('fixupRunning')
        try {
          const result = await invoke<string>('git_fixup', { path: wt.path, target: entry.hash, base: worktreeBase, files, patch: selectedPatch })
          recordOperation(wt, 'fixup + autosquash', 'success', `${entry.short} ${entry.subject}`)
          if (result === 'paused') {
            showRebasePaused(ctx, wt, await invoke<RebaseStatus>('git_rebase_status', { path: wt.path }))
            return
          }
          statusEl.textContent = taskT('changesIntegrated')
          void showChanges(ctx, wt); void load(ctx)
        } catch (e) {
          recordOperation(wt, 'fixup + autosquash', 'error', String(e))
          statusEl.textContent = String(e).slice(0, 160)
          list.querySelectorAll('button').forEach(button => { button.disabled = false })
        }
      })
      header.append(
        expandBtn,
        Object.assign(document.createElement('span'), { className: 'tasks-log-short', textContent: entry.short }),
        Object.assign(document.createElement('span'), { className: 'tasks-rebase-subject', textContent: entry.subject }),
        ...(overlap.length ? [Object.assign(document.createElement('span'), {
          className: 'tasks-fixup-match-badge',
          textContent: taskT('recommendedMatch', { count: overlap.length }),
          title: overlap.join('\n'),
        })] : []),
        ...(blame ? [Object.assign(document.createElement('span'), {
          className: 'tasks-fixup-blame-badge',
          textContent: taskT('blameLines', { count: blame }),
          title: taskT('blameHint', { files: blameFiles.join(', ') }),
        })] : []),
        ...(!overlap.length && !blame && history ? [Object.assign(document.createElement('span'), {
          className: 'tasks-fixup-history-badge',
          textContent: taskT('historyScore', { count: history }),
          title: taskT('historyHint', { files: historyFiles.join(', ') }),
        })] : []),
        statusEl,
        chooseBtn,
      )
      item.append(header, filesEl)
      list.appendChild(item)
    }
    wrap.appendChild(list)
    showDetail(ctx, wrap)
  } catch (e) {
    showDetail(ctx, note(String(e), 'db-detail-error'))
  }
}

// ---- detail: automatic history backups ----
