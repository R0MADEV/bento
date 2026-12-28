import { invoke } from '@tauri-apps/api/core'
import { followTaskRepos, loadTaskRepos, taskRepos } from '../../core/git/taskRepos'
import { reviewT } from './i18n'

// Which project Review is on, picked as Tasks picks it: from the projects
// registered in the core (`bento_core::task_repos`), the last one remembered.
// The folder button still opens any other folder.

/** Where the project Review was on last is remembered. */
export const REPO_KEY = 'bento.review.repo'

export interface StartingRepoInput {
  /// The folder Review was opened on (the session's, else the one remembered).
  candidate: string
  candidateIsRepo: boolean
  /// The project picked last.
  saved: string
  registered: string[]
}

/// The project Review starts on: the folder it was opened on when that is a
/// repository; else the remembered project, or the first one registered.
export function startingRepo({ candidate, candidateIsRepo, saved, registered }: StartingRepoInput): string {
  if (candidate && candidateIsRepo) return candidate
  if (saved && registered.includes(saved)) return saved
  return registered[0] ?? candidate
}

/// The registered projects; none while the list could not be read.
function registered(): string[] {
  const repos: unknown = taskRepos()
  return Array.isArray(repos) ? (repos as string[]) : []
}

/** A project's name: the last part of its folder, whatever the slashes. */
export function projectName(repo: string): string {
  return repo.replace(/\\/g, '/').replace(/\/$/, '').split('/').pop() ?? repo
}

export interface ReviewProjectDeps {
  getRepoPath: () => string
  /// Opens `repo` in Review, as the folder button does.
  openRepo: (repo: string) => void
}

export interface ReviewProjectSelect {
  element: HTMLSelectElement
  /// Lists the projects again, the open one selected.
  refresh: () => Promise<void>
  /// Picks the project Review starts on and opens it when it is not the one
  /// already open. Gives the project it is on.
  start: () => Promise<string>
  dispose: () => void
}

export function buildReviewProjectSelect(deps: ReviewProjectDeps): ReviewProjectSelect {
  const element = document.createElement('select')
  element.className = 'tasks-create-repo review-project-select'
  element.title = reviewT('selectProject')

  const render = (): void => {
    const current = deps.getRepoPath()
    const listed = [...registered()]
    // A folder opened with the folder button, shown so the select says where Review is.
    if (current && !listed.includes(current)) listed.push(current)
    element.replaceChildren()
    for (const repo of listed) {
      element.appendChild(Object.assign(document.createElement('option'), { value: repo, textContent: projectName(repo) }))
    }
    element.value = current
    element.classList.toggle('hidden', listed.length === 0)
  }

  element.addEventListener('change', () => {
    if (element.value && element.value !== deps.getRepoPath()) deps.openRepo(element.value)
  })

  const stopFollowing = followTaskRepos(render)

  const refresh = async (): Promise<void> => {
    await loadTaskRepos()
    render()
  }

  const start = async (): Promise<string> => {
    await loadTaskRepos()
    const candidate = deps.getRepoPath()
    const candidateIsRepo = candidate ? await invoke<boolean>('review_is_repo', { cwd: candidate }).catch(() => true) : false
    const repo = startingRepo({ candidate, candidateIsRepo, saved: localStorage.getItem(REPO_KEY) ?? '', registered: registered() })
    if (repo && repo !== candidate) deps.openRepo(repo)
    render()
    return repo
  }

  return { element, refresh, start, dispose: stopFollowing }
}
