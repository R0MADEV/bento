import { invoke } from '@tauri-apps/api/core'
import type { Worktree } from '../../core/git/worktree'
import { mapWithConcurrency } from '../../core/git/rebaseWorkflow'
import { fetchTaskIssue, type TaskIssue } from './taskJiraClient'
import type { RebaseStatus } from '../../core/git/gitTypes'
import { applyOverview, loadTaskOverview, type TaskState } from './taskOverview'
import { taskT } from './i18n'
import { taskGit } from './taskGitClient'
import { gitClient } from '../../core/git/gitClient'

export async function loadTaskData(options: {
  repoPath: string
  panelStore: { loadSettings: (folder: string) => Promise<void>; savedBase: () => string | null; setBase: (base: string) => void; selected: () => string | null; setSelected: (path: string) => void }
  baseSelect: HTMLSelectElement
  filterInput: HTMLInputElement
  listWrap: HTMLElement
  fetchAgeEl: HTMLElement
  note: (text: string, cls?: string) => HTMLElement
  setBaseBranch: (base: string) => void
  setWorktrees: (items: Worktree[]) => void
  maps: TaskState & { issue: Map<string, TaskIssue | null> }
  renderList: (statuses: Map<string, number>, runningPaths: Set<string>) => void | Promise<void>
  shouldRestoreSelection: () => boolean
  selectRow: (row: HTMLElement) => void
  showChanges: (wt: Worktree) => void
  showRebasePaused: (wt: Worktree, status: RebaseStatus) => void
}): Promise<void> {
  const { repoPath, panelStore, baseSelect, filterInput, listWrap, fetchAgeEl, note, setBaseBranch, setWorktrees, maps, renderList, shouldRestoreSelection, selectRow, showChanges, showRebasePaused } = options
  baseSelect.disabled = false
  filterInput.style.display = ''
  // "Loading…" only for a list with nothing on it yet: a reload keeps the
  // rows shown until the new ones replace them.
  if (!listWrap.querySelector('.tasks-row')) listWrap.replaceChildren(note(taskT('loading'), 'db-detail-loading'))
  // Capture restoration state before any asynchronous enrichment. A user may
  // select a freshly rendered row while Docker/Jira/GitHub data is still
  // loading; that new interaction must not be mistaken for startup recovery
  // and rebuild the detail view underneath their input.
  const savedPath = panelStore.selected()
  try {
    const [defaultBranch, remoteBranches] = await Promise.all([
      gitClient.defaultBranch(repoPath),
      taskGit.remoteBranches(repoPath).catch(() => [] as string[]),
      panelStore.loadSettings(repoPath),
    ])
    if (!remoteBranches.includes(defaultBranch)) remoteBranches.unshift(defaultBranch)
    const savedBase = panelStore.savedBase()
    const baseBranch = savedBase && remoteBranches.includes(savedBase) ? savedBase : defaultBranch
    panelStore.setBase(baseBranch); setBaseBranch(baseBranch)
    baseSelect.replaceChildren(...remoteBranches.map(branch => Object.assign(document.createElement('option'), { value: branch, textContent: taskT('baseOption', { branch }), selected: branch === baseBranch })))
    const worktrees = await taskGit.worktrees(repoPath)
    setWorktrees(worktrees)
    // Worktree discovery is the only data required to build the task list.
    // Render it immediately: optional integrations such as Docker, Jira and
    // GitHub CLI can be slow (or wait for a daemon/login) on CI and Windows,
    // but must never leave the whole panel stuck on “Loading…”.
    void renderList(new Map(worktrees.map(wt => [wt.path, 0])), new Set())
    // When the repo was last fetched is shown when it comes: nothing waits on it.
    if (worktrees[0]) {
      void invoke<{ fetchedAt: number }>('git_fetch_info', { path: worktrees[0].path })
        .catch(() => ({ fetchedAt: 0 }))
        .then(({ fetchedAt }) => showFetchAge(fetchAgeEl, fetchedAt))
    } else showFetchAge(fetchAgeEl, 0)
    // The issue each branch names comes from Jira on its own, and is patched
    // in when it comes: ahead/behind, the PR, the rebase and the selection
    // being restored no longer wait for the slowest lookup.
    const issues = mapWithConcurrency(worktrees, 4, async wt => { maps.issue.set(wt.path, await fetchTaskIssue(wt.branch)) })
    // Everything the rows show, in one answer from the core. Without the
    // daemon the rows stay as drawn, with nothing more on them.
    const { statuses, running: runningPaths } = applyOverview(await loadTaskOverview(repoPath, baseBranch).catch(() => []), maps)
    // The rows must be on screen before the saved one is looked up among them.
    await renderList(statuses, runningPaths)
    const selectedWt = shouldRestoreSelection()
      ? worktrees.find(w => maps.rebase.get(w.path)?.active) ?? (savedPath ? worktrees.find(w => w.path === savedPath) : undefined)
      : undefined
    if (selectedWt) {
      const rows = listWrap.querySelectorAll<HTMLElement>('.tasks-row')
      const row = [...rows].find(item => item.dataset.path === selectedWt.path)
      if (row) {
        selectRow(row); panelStore.setSelected(selectedWt.path)
        const rebase = maps.rebase.get(selectedWt.path)
        if (rebase?.active) showRebasePaused(selectedWt, rebase); else showChanges(selectedWt)
      }
    }
    await issues
    const isAnyIssue = [...maps.issue.values()].some(issue => issue !== null)
    if (isAnyIssue) await renderList(statuses, runningPaths)
  } catch (error) { listWrap.replaceChildren(note(String(error), 'db-detail-error')) }
}

function showFetchAge(fetchAgeEl: HTMLElement, fetchedAt: number): void {
  if (!fetchedAt) {
    fetchAgeEl.textContent = taskT('noFetch')
    fetchAgeEl.classList.add('tasks-fetch-age--stale')
    return
  }
  const ageMinutes = Math.max(0, Math.floor((Date.now() / 1000 - fetchedAt) / 60))
  fetchAgeEl.textContent = fetchAgeText(ageMinutes)
  fetchAgeEl.classList.toggle('tasks-fetch-age--stale', ageMinutes > 60)
  fetchAgeEl.title = new Date(fetchedAt * 1000).toLocaleString()
}

function fetchAgeText(ageMinutes: number): string {
  if (ageMinutes < 1) return taskT('fetchNow')
  if (ageMinutes < 60) return taskT('fetchMinutes', { count: ageMinutes })
  return taskT('fetchHours', { count: Math.floor(ageMinutes / 60) })
}
