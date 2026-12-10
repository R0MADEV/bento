import { invoke } from '@tauri-apps/api/core'
import { appendOperation, type GitOperationEntry } from '../../core/git/rebaseWorkflow'

/** A project's settings, kept by the core for every client (`bento_review::project_settings`). */
interface ProjectSettings {
  base?: string | null
  projectKey?: string | null
  devcontainerDir?: string | null
}

const LEGACY_SETTINGS = ['base', 'projectKey', 'devcontainerDir'] as const
import { addTaskRepo, removeTaskRepo, taskRepos } from '../../core/git/taskRepos'

export class TaskPanelStore {
  private readonly prefix: string
  private settingsFolder = ''
  private settings: ProjectSettings = {}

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
  }

  // The repositories are shared with the CLI and every Tasks panel
  // (`core/git/taskRepos`); the rest of this store is this panel's own.
  repositories(): string[] { return taskRepos() }
  addRepository(path: string): Promise<void> { return addTaskRepo(path) }
  removeRepository(path: string): Promise<void> { return removeTaskRepo(path) }

  /// Reads the settings of the project `folder` is in from the core. What this
  /// window kept on its own before goes there the first time, and is dropped here.
  async loadSettings(folder: string): Promise<void> {
    this.settingsFolder = folder
    const saved = await invoke<ProjectSettings>('project_settings_get', { folder }).catch(() => ({}))
    this.settings = { ...saved }
    // The old keys were this panel's, for the repository it had open.
    const isPanelRepository = folder === this.repository()
    if (!isPanelRepository) return
    let moved = false
    for (const name of LEGACY_SETTINGS) {
      const legacy = localStorage.getItem(this.key(name))
      localStorage.removeItem(this.key(name))
      if (!legacy || this.settings[name]) continue
      this.settings[name] = legacy
      moved = true
    }
    if (moved) this.saveSettings()
  }

  private saveSettings(): void {
    const settings = { base: this.settings.base ?? null, projectKey: this.settings.projectKey ?? null, devcontainerDir: this.settings.devcontainerDir ?? null }
    void invoke('project_settings_set', { folder: this.settingsFolder, settings }).catch(() => {})
  }

  private setSetting(name: keyof ProjectSettings, value: string | null): void {
    this.settings[name] = value
    this.saveSettings()
  }

  projectKey(): string | null { return this.settings.projectKey || null }
  setProjectKey(projectKey: string): void { this.setSetting('projectKey', projectKey.trim() || null) }

  devcontainerDir(): string | null { return this.settings.devcontainerDir || null }
  setDevcontainerDir(path: string): void { this.setSetting('devcontainerDir', path) }

  base(): string { return this.settings.base || 'main' }
  savedBase(): string | null { return this.settings.base || null }
  setBase(branch: string): void { this.setSetting('base', branch) }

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
