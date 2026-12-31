import { taskAgentsScope } from '../agents/taskHubs'
import { invoke } from '@tauri-apps/api/core'
import { loadTaskRepos } from '../../core/git/taskRepos'
import { confirm as askConfirm } from '@tauri-apps/plugin-dialog'
import type { Worktree } from '../../core/git/worktree'
import { fetchTaskIssue } from './taskJiraClient'
import { taskT } from './i18n'
import { taskGit } from './taskGitClient'
import { gitClient } from '../../core/git/gitClient'
import type { IsolateResult } from '../../generated/bindings/IsolateResult'
import { loadTaskData } from './TaskDataLoader'
import { applyOverview, loadTaskOverview } from './taskOverview'
import type { TasksPanelCtx } from './tasksPanelContext'
import { disposeDetail, prepareTaskDevcontainer, repositoryFor, selectRow, selectWorktree, taskStateOf } from './tasksPanelContext'
import { note, showDetail } from './tasksPanelHelpers'
import { renderList, refreshCreateForm } from './tasksListView'
import { announceWorktreeRemoved } from '../../core/web/worktreeRemoved'
import { showChanges } from './tasksDiffView'
import { showRebasePaused } from './tasksRebaseView'
import { loadReposInStages } from './multiRepoLoad'

// ---- mutations ----
export async function createTask(ctx: TasksPanelCtx, name: string, repository = ctx.repoPath): Promise<void> {
  if (!name || !repository) return
  // Said above the rows, which stay on screen until the new list replaces them.
  const creating = note(taskT('creatingTask'), 'db-detail-loading')
  ctx.listWrap.prepend(creating)
  try {
    // The daemon makes it as every client does: its branch and folder named,
    // the worktree made, its Docker stack isolated.
    const made = await invoke<{ path: string; isolate: IsolateResult | null; noCompose: boolean; isolateError: string | null }>('task_new', { repo: repository, name })
    const path = made.path
    await load(ctx)
    const wt = ctx.worktrees.find(w => w.path === path)
    const row = [...ctx.listWrap.querySelectorAll<HTMLElement>('.tasks-row')].find(item => item.dataset.path === path)
    if (wt && row) {
      selectWorktree(ctx, row, wt)
      row.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }
    if (made.isolate && wt) ctx.dockerView.show(made.isolate, wt)
    if (made.isolate) return
    if (made.isolateError) { showDetail(ctx, note(made.isolateError, 'db-detail-error')); return }
    // No root docker-compose.yml → maybe a devcontainer project (compose under .devcontainer/).
    if (made.noCompose && wt) {
      const prepared = await prepareTaskDevcontainer(ctx, wt)
      if (!prepared) void showChanges(ctx, wt)
    }
  } catch (e) { creating.replaceWith(note(String(e), 'db-detail-error')) }
}

export async function deleteWorktree(ctx: TasksPanelCtx, wt: Worktree): Promise<void> {
  const { total } = await taskGit.safeStatus(wt.path)
  const ok = await askConfirm(
    total > 0 ? taskT('deleteDirtyQuestion', { branch: wt.branch ?? '', count: total }) : taskT('deleteQuestion', { branch: wt.branch ?? '' }),
    { title: taskT('deleteTask'), kind: total > 0 ? 'warning' : 'info' },
  )
  if (!ok) return
  try {
    // The daemon deletes it as every client does: stack stopped, worktree (its
    // branch stays), its terminals closed, its agents' history dropped.
    await invoke('task_delete', { repo: repositoryFor(ctx, wt), path: wt.path, force: total > 0 })
    // What only this window holds: the worktree's agents hub and its list.
    ctx.forgetTerminal(wt.path)
    try { localStorage.removeItem(`${taskAgentsScope(wt.path)}.sessions`) } catch { /* ignore */ }
    // Its page (if shown here) closes, and its browser data goes with it:
    // cookies, sessions, storage and cache of a task that no longer exists.
    disposeDetail(ctx)
    announceWorktreeRemoved(wt.path)
    showDetail(ctx, note(taskT('selectTask'), 'db-detail-hint'))
    await load(ctx)
  } catch (e) { await askConfirm(String(e), { title: taskT('genericError'), kind: 'error' }) }
}

// ---- load ----
export async function loadMultiRepo(ctx: TasksPanelCtx, repos: string[]): Promise<void> {
  // The rows shown stay until the new ones replace them.
  if (!ctx.listWrap.querySelector('.tasks-row')) ctx.listWrap.replaceChildren(note(taskT('loading'), 'db-detail-loading'))
  ctx.repoOf.clear()
  ctx.baseOf.clear()
  for (const map of [ctx.issueMap, ctx.prStatusMap, ctx.backupStatusMap, ctx.rebaseStatusMap, ctx.upstreamStatusMap, ctx.factsMap]) map.clear()
  ctx.aheadBehindMap.clear()
  // What the rows were last drawn with, so the issues coming last redraw them as they are.
  let shown = { statuses: new Map<string, number>(), running: new Set<string>() }
  try {
    await loadReposInStages(repos, {
      defaultBranch: repo => gitClient.defaultBranch(repo),
      worktrees: repo => taskGit.worktrees(repo),
      // Everything the rows show, one answer per project from the core.
      overview: (repo, base) => loadTaskOverview(repo, base),
      // The issue each branch names comes from Jira on its own.
      issue: async wt => { ctx.issueMap.set(wt.path, await fetchTaskIssue(wt.branch)) },
      showRows: async repoData => {
        const worktrees = []
        for (const { repo, base, worktrees: items } of repoData) {
          for (const wt of items) {
            ctx.repoOf.set(wt.path, repo)
            ctx.baseOf.set(wt.path, base)
            worktrees.push(wt)
          }
        }
        ctx.worktrees = worktrees
        shown = { statuses: new Map(worktrees.map(wt => [wt.path, 0])), running: new Set() }
        await renderList(ctx, shown.statuses, shown.running)
      },
      showOverview: async rows => {
        const { statuses, running } = applyOverview(rows, taskStateOf(ctx))
        shown = { statuses, running }
        await renderList(ctx, statuses, running)
      },
      showIssues: async () => {
        const isAnyIssue = [...ctx.issueMap.values()].some(issue => issue !== null)
        if (isAnyIssue) await renderList(ctx, shown.statuses, shown.running)
      },
    })
  } catch (error) {
    ctx.listWrap.replaceChildren(note(String(error), 'db-detail-error'))
  }
}

export async function load(ctx: TasksPanelCtx): Promise<void> {
  await loadTaskRepos()
  const repos = ctx.panelStore.repositories()
  if (repos.length === 0) {
    ctx.baseSelect.disabled = true
    ctx.filterInput.style.display = 'none'
    ctx.baseRow.style.display = 'none'
    ctx.repoPath = ''
    ctx.updateRepoBtn()
    ctx.removeRepoBtn.style.display = 'none'
    refreshCreateForm(ctx)
    ctx.listWrap.replaceChildren(note(taskT('selectRepoHint')))
    return
  }
  // Protect the principal repo: only offer to remove it when another repo
  // remains, so a stray click can never leave Bento with no repositories.
  ctx.removeRepoBtn.style.display = repos.length > 1 ? '' : 'none'
  ctx.repoPath = repos[0]!
  if (!repos.includes(ctx.selectedRepositoryPath)) ctx.selectedRepositoryPath = ctx.repoPath
  ctx.updateRepoBtn()
  if (repos.length > 1) {
    ctx.filterInput.style.display = ''
    ctx.baseRow.style.display = 'none'
    await loadMultiRepo(ctx, repos)
    return
  }
  ctx.baseSelect.disabled = false
  ctx.baseRow.style.display = ''
  const selectionVersionAtLoad = ctx.selectionVersion
  await loadTaskData({
    repoPath: ctx.repoPath,
    panelStore: ctx.panelStore,
    baseSelect: ctx.baseSelect,
    filterInput: ctx.filterInput,
    listWrap: ctx.listWrap,
    fetchAgeEl: ctx.fetchAgeEl,
    note,
    setBaseBranch: value => { ctx.baseBranch = value },
    setWorktrees: value => { ctx.worktrees = value },
    maps: { ...taskStateOf(ctx), issue: ctx.issueMap },
    renderList: (statuses, runningPaths) => renderList(ctx, statuses, runningPaths),
    shouldRestoreSelection: () => ctx.selectionVersion === selectionVersionAtLoad,
    selectRow: row => selectRow(ctx, row),
    showChanges: wt => void showChanges(ctx, wt),
    showRebasePaused: (wt, st) => showRebasePaused(ctx, wt, st),
  })
  ctx.repoOf.clear()
  ctx.baseOf.clear()
  ctx.worktrees.forEach(w => {
    ctx.repoOf.set(w.path, ctx.repoPath)
    ctx.baseOf.set(w.path, ctx.baseBranch)
  })
}
