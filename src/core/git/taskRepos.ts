import { invoke } from '@tauri-apps/api/core'
import { createListenerScope } from '../../adapters/listenerScope'

// The Tasks panel's repositories live in the store the CLI reads too
// (`bento_core::task_repos`): the projects you add here are the ones the
// terminal lists. They were in this browser only, one list per panel.
//
// Kept in memory while in use, because the panel reads them on every render;
// writes go to the store.

const LIST_PREFIX = 'bento.tasks.repos.'
const SINGLE_PREFIX = 'bento.tasks.repo.'

let repos: string[] = []
let loading: Promise<void> | null = null

/// Fetches the list once, however many panels ask. The first time ever (the
/// store was never written) every panel's old list is moved in, merged; the old
/// keys are left where they were, as a backup.
export function loadTaskRepos(): Promise<void> {
  loading ??= fetchRepos()
  return loading
}

async function fetchRepos(): Promise<void> {
  const answer = await invoke<string[] | null>('task_repos_get').then(
    stored => ({ reached: true, stored }),
    () => ({ reached: false, stored: null }),
  )
  if (answer.stored !== null) {
    repos = answer.stored
    return
  }
  const legacy = legacyRepos()
  // Unreachable store: show what this browser had, but write nothing over it.
  if (!answer.reached) {
    repos = legacy
    return
  }
  // Moved in as the core keeps a list: no trailing slash, no repeats.
  repos = await invoke<string[]>('task_repos_set', { repos: legacy }).catch(() => legacy)
}

/// Every panel's old list, as `TaskPanelStore` read it: its `repos` key when
/// written, else its single legacy `repo`.
function legacyRepos(): string[] {
  const panels = new Set<string>()
  const keys = Array.from({ length: localStorage.length }, (_, index) => localStorage.key(index) ?? '')
  for (const key of keys) {
    if (key.startsWith(LIST_PREFIX)) panels.add(key.slice(LIST_PREFIX.length))
    if (key.startsWith(SINGLE_PREFIX)) panels.add(key.slice(SINGLE_PREFIX.length))
  }
  const repos: string[] = []
  for (const panel of panels) repos.push(...panelRepos(panel))
  return repos
}

function panelRepos(panel: string): string[] {
  const stored = localStorage.getItem(LIST_PREFIX + panel)
  if (stored !== null) {
    try {
      const parsed: unknown = JSON.parse(stored)
      if (Array.isArray(parsed)) return parsed.filter((repo): repo is string => typeof repo === 'string')
    } catch { /* corrupt: fall back to the single repo, as before */ }
  }
  const single = localStorage.getItem(SINGLE_PREFIX + panel)
  return single ? [single] : []
}

export function taskRepos(): string[] {
  return repos
}

/// Adds a repo by the core's rule and write, the ones the CLI uses, and shows
/// the list the core says is left. After the first load, so a change made early
/// cannot get ahead of moving the old lists in.
export function addTaskRepo(repo: string): Promise<void> {
  return changeRepos('task_repos_add', repo)
}

export function removeTaskRepo(repo: string): Promise<void> {
  return changeRepos('task_repos_remove', repo)
}

async function changeRepos(command: 'task_repos_add' | 'task_repos_remove', repo: string): Promise<void> {
  await loadTaskRepos()
  repos = await invoke<string[]>(command, { repo }).catch(() => repos)
}

/// Reads the list again each time the daemon says another client changed it
/// (`shared.changed`, from `bento_core::shared`), then calls `onChanged`.
/// Returns how to stop following it.
export function followTaskRepos(onChanged: () => void): () => void {
  const scope = createListenerScope()
  void scope.listen<string>('shared-changed', event => {
    if (event.payload !== 'task-repos') return
    loading = fetchRepos()
    void loading.then(onChanged)
  })
  return () => scope.close()
}
