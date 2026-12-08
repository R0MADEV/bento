import { invoke } from '@tauri-apps/api/core'
import { addRepo } from './repoList'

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
let loaded = false
// A change made before the store answered: kept, not written, so it can
// neither be dropped by the answer nor overwrite the stored list on its own.
let changedEarly = false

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
  const base = answer.stored ?? legacyRepos()
  const merged = changedEarly ? repos.reduce(addRepo, base) : base
  repos = merged
  loaded = true
  // Unreachable store: show what this browser had, but write nothing over it.
  const mustWrite = answer.reached && (answer.stored === null || changedEarly)
  if (mustWrite) await persist()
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
  return [...panels].flatMap(panelRepos).reduce(addRepo, [] as string[])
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

async function persist(): Promise<void> {
  await invoke('task_repos_set', { repos }).catch(() => {})
}

export function taskRepos(): string[] {
  return repos
}

export function setTaskRepos(next: string[]): void {
  repos = next
  if (!loaded) {
    changedEarly = true
    return
  }
  void persist()
}
