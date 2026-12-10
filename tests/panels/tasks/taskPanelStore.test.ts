// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// The core's store of project settings (`bento_review::project_settings`), by repo.
const core = vi.hoisted(() => new Map<string, Record<string, string | null>>())
const invoke = vi.hoisted(() => vi.fn(async (command: string, args: { folder: string; settings?: Record<string, string | null> }) => {
  if (command === 'project_settings_get') return core.get(args.folder) ?? {}
  if (command === 'project_settings_set') { core.set(args.folder, args.settings ?? {}); return undefined }
  return undefined
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { TaskPanelStore } from '../../../src/panels/tasks/TaskPanelStore'

describe('TaskPanelStore', () => {
  const values = new Map<string, string>()
  beforeEach(() => {
    values.clear()
    core.clear()
    invoke.mockClear()
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('keeps repositories and selections isolated per panel', () => {
    const first = new TaskPanelStore('one')
    const second = new TaskPanelStore('two')
    first.setRepository('/first')
    second.setRepository('/second')
    first.setSelected('/first/task')
    expect(first.repository()).toBe('/first')
    expect(second.repository()).toBe('/second')
    expect(first.selected()).toBe('/first/task')
    expect(second.selected()).toBeNull()
  })

  it('redacts credentials and clears one branch operation history', () => {
    const store = new TaskPanelStore('one')
    store.recordOperation('/repo', 'feat/a', 'push', 'error', 'token=secret-value')
    store.recordOperation('/repo', 'feat/b', 'push', 'success', 'ok')
    expect(store.operations()[0].detail).not.toContain('secret-value')
    store.clearOperations('/repo', 'feat/a')
    expect(store.operations().map(entry => entry.branch)).toEqual(['feat/b'])
  })

  it("keeps a project's base, stack key and devcontainer in the core, for the phone and the CLI too", async () => {
    const store = new TaskPanelStore('one')
    await store.loadSettings('/repo-a')
    store.setBase('origin/develop')
    store.setProjectKey('company--repo-a')
    store.setDevcontainerDir('apps/api/.devcontainer')
    expect(core.get('/repo-a')).toEqual({ base: 'origin/develop', projectKey: 'company--repo-a', devcontainerDir: 'apps/api/.devcontainer' })

    const another = new TaskPanelStore('two')
    await another.loadSettings('/repo-a')
    expect(another.savedBase()).toBe('origin/develop')
    expect(another.projectKey()).toBe('company--repo-a')
    expect(another.devcontainerDir()).toBe('apps/api/.devcontainer')

    await another.loadSettings('/repo-b')
    expect(another.savedBase()).toBeNull()
    expect(another.projectKey()).toBeNull()
  })

  it('moves what this window kept on its own into the core, once', async () => {
    const store = new TaskPanelStore('one')
    store.setRepository('/repo-a')
    values.set('bento.tasks.base.one', 'origin/main')
    values.set('bento.tasks.projectKey.one', 'legacy')
    await store.loadSettings('/repo-a')
    expect(store.savedBase()).toBe('origin/main')
    expect(core.get('/repo-a')).toMatchObject({ base: 'origin/main', projectKey: 'legacy' })
    expect(values.has('bento.tasks.base.one')).toBe(false)
  })
})
