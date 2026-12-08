import { appendOperation, type GitOperationEntry } from '../../core/git/rebaseWorkflow'
import { addRepo, removeRepo } from '../../core/git/repoList'
import { setTaskRepos, taskRepos } from '../../core/git/taskRepos'

export class TaskPanelStore {
  private readonly prefix: string

  constructor(panelId: string) {
    this.prefix = `bento.tasks.${panelId}`
  }

  private key(name: string): string {
    // Preserve existing keys while centralizing their construction.
    return `bento.tasks.${name}.${this.prefix.slice('bento.tasks.'.length)}`
  }

  repository(): string { return localStorage.getItem(this.key('repo')) ?? '' }
  setRepository(path: string): void {
    localStorage.setItem(this.key('repo'), path)
    localStorage.removeItem(this.key('base'))
    localStorage.removeItem(this.key('projectKey'))
    localStorage.removeItem(this.key('devcontainerDir'))
  }

  // The repositories are shared with the CLI and every Tasks panel
  // (`core/git/taskRepos`); the rest of this store is this panel's own.
  repositories(): string[] { return taskRepos() }
  addRepository(path: string): void { setTaskRepos(addRepo(taskRepos(), path)) }
  removeRepository(path: string): void { setTaskRepos(removeRepo(taskRepos(), path)) }

  projectKey(): string | null { return localStorage.getItem(this.key('projectKey')) }
  setProjectKey(projectKey: string): void {
    if (projectKey.trim()) localStorage.setItem(this.key('projectKey'), projectKey.trim())
    else localStorage.removeItem(this.key('projectKey'))
  }

  devcontainerDir(): string | null { return localStorage.getItem(this.key('devcontainerDir')) }
  setDevcontainerDir(path: string): void { localStorage.setItem(this.key('devcontainerDir'), path) }

  base(): string { return localStorage.getItem(this.key('base')) ?? 'main' }
  savedBase(): string | null { return localStorage.getItem(this.key('base')) }
  setBase(branch: string): void { localStorage.setItem(this.key('base'), branch) }

  selected(): string | null { return localStorage.getItem(this.key('selected')) }
  setSelected(path: string): void { localStorage.setItem(this.key('selected'), path) }

  sidebarWidth(): number | null {
    const width = Number(localStorage.getItem(this.key('sidebarWidth')))
    const isValidWidth = Number.isFinite(width) && width > 0
    return isValidWidth ? width : null
  }
  setSidebarWidth(width: number): void { localStorage.setItem(this.key('sidebarWidth'), String(Math.round(width))) }

  operations(): GitOperationEntry[] {
    try { return JSON.parse(localStorage.getItem(this.key('gitOperations')) ?? '[]') as GitOperationEntry[] }
    catch { return [] }
  }

  recordOperation(repository: string, branch: string, operation: string, status: 'success' | 'error', detail: string): void {
    const entries = appendOperation(this.operations(), {
      repository,
      branch,
      operation,
      status,
      detail: detail.replace(/(token|password|authorization)\s*[:=]\s*\S+/gi, '$1=[hidden]').slice(0, 500),
    })
    localStorage.setItem(this.key('gitOperations'), JSON.stringify(entries))
  }

  clearOperations(repository: string, branch: string): void {
    const remaining = this.operations().filter(entry => entry.repository !== repository || entry.branch !== branch)
    localStorage.setItem(this.key('gitOperations'), JSON.stringify(remaining))
  }
}
