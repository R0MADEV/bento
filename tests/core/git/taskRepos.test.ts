// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => null),
  heard: new Map<string, (event: { payload: unknown }) => void>(),
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (event: string, handler: (event: { payload: unknown }) => void) => {
    mocks.heard.set(event, handler)
    return () => mocks.heard.delete(event)
  },
}))

async function fresh() {
  vi.resetModules()
  return import('../../../src/core/git/taskRepos')
}

function storeAnswers(repos: string[] | null, cleaned: string[] = []) {
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'task_repos_get') return repos
    if (cmd === 'task_repos_set') return cleaned
    return null
  })
}

const saved = () => mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'task_repos_set').map(([, args]) => (args as { repos: string[] }).repos)

describe('the Tasks repositories, shared with the CLI', () => {
  beforeEach(() => {
    localStorage.clear()
    mocks.invoke.mockReset()
  })

  it("uses what is in the store and does not touch the browser's", async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify(['/viejo']))
    storeAnswers(['/r/deitu'])
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual(['/r/deitu'])
    expect(saved()).toEqual([])
    expect(localStorage.getItem('bento.tasks.repos.p1')).toBe(JSON.stringify(['/viejo']))
  })

  it("the first time it merges every panel's list and saves them, without deleting them from the browser", async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify(['/r/deitu', '/r/ivoz']))
    localStorage.setItem('bento.tasks.repos.p2', JSON.stringify(['/r/ivoz/', '/r/aps']))
    localStorage.setItem('bento.tasks.repo.p3', '/r/solo')
    storeAnswers(null, ['/r/deitu', '/r/ivoz', '/r/aps', '/r/solo'])
    const repos = await fresh()
    await repos.loadTaskRepos()
    // Sent as they were; the core leaves them without slashes or repeats.
    expect(saved()).toEqual([['/r/deitu', '/r/ivoz', '/r/ivoz/', '/r/aps', '/r/solo']])
    expect(repos.taskRepos()).toEqual(['/r/deitu', '/r/ivoz', '/r/aps', '/r/solo'])
    expect(localStorage.getItem('bento.tasks.repos.p1')).not.toBeNull()
  })

  it('a panel with its list already written does not contribute its old standalone repo', async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify([]))
    localStorage.setItem('bento.tasks.repo.p1', '/r/borrado')
    storeAnswers(null)
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual([])
  })

  it("if the store does not answer, it shows the browser's but writes nothing", async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify(['/r/deitu']))
    mocks.invoke.mockRejectedValue(new Error('sin backend'))
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual(['/r/deitu'])
    expect(saved()).toEqual([])
  })

  // The rule (no trailing slash, no duplicates) and the write belong to the core, the same ones
  // the CLI uses: the app shows the list the core says remains.
  it('adding and removing is done by the core, and the list is the one it says', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'task_repos_get') return ['/r/a']
      if (cmd === 'task_repos_add') return ['/r/a', '/r/b']
      if (cmd === 'task_repos_remove') return ['/r/b']
      return null
    })
    const repos = await fresh()
    await repos.loadTaskRepos()

    await repos.addTaskRepo('/r/b/')
    expect(repos.taskRepos()).toEqual(['/r/a', '/r/b'])
    await repos.removeTaskRepo('/r/a')
    expect(repos.taskRepos()).toEqual(['/r/b'])
    expect(mocks.invoke).toHaveBeenCalledWith('task_repos_add', { repo: '/r/b/' })
    expect(mocks.invoke).toHaveBeenCalledWith('task_repos_remove', { repo: '/r/a' })
  })

  it('a repo added before the store answers waits for the load, and is not lost', async () => {
    let answer: (repos: string[]) => void = () => {}
    mocks.invoke.mockImplementation((cmd: string) => {
      if (cmd === 'task_repos_get') return new Promise(resolve => { answer = resolve })
      if (cmd === 'task_repos_add') return Promise.resolve(['/r/a', '/r/nuevo'])
      return Promise.resolve(null)
    })
    const repos = await fresh()
    const adding = repos.addTaskRepo('/r/nuevo')
    await Promise.resolve()
    expect(mocks.invoke.mock.calls.map(([cmd]) => cmd)).not.toContain('task_repos_add')

    answer(['/r/a'])
    await adding
    expect(repos.taskRepos()).toEqual(['/r/a', '/r/nuevo'])
  })

  it('if the core does not answer on add, the list stays as it was', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'task_repos_get') return ['/r/a']
      throw new Error('sin backend')
    })
    const repos = await fresh()
    await repos.loadTaskRepos()

    await repos.addTaskRepo('/r/b')
    expect(repos.taskRepos()).toEqual(['/r/a'])
  })

  it('requests it only once even if several panels ask', async () => {
    storeAnswers(['/r/a'])
    const repos = await fresh()
    await Promise.all([repos.loadTaskRepos(), repos.loadTaskRepos()])
    expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'task_repos_get')).toHaveLength(1)
  })

  // The CLI, or the phone through the daemon, changed the list: the daemon says so
  // (`shared.changed`) and the app reads it again instead of showing an old one.
  it('when another client changes the list, it rereads it and notifies', async () => {
    let stored = ['/r/a']
    mocks.invoke.mockImplementation(async (cmd: string) => (cmd === 'task_repos_get' ? stored : null))
    const repos = await fresh()
    await repos.loadTaskRepos()
    const changed = vi.fn()
    const stop = repos.followTaskRepos(changed)
    await Promise.resolve()

    mocks.heard.get('shared-changed')?.({ payload: 'jira-choice' })
    await vi.waitFor(() => expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'task_repos_get')).toHaveLength(1))
    stored = ['/r/a', '/r/cli']
    mocks.heard.get('shared-changed')?.({ payload: 'task-repos' })

    await vi.waitFor(() => expect(changed).toHaveBeenCalledTimes(1))
    expect(repos.taskRepos()).toEqual(['/r/a', '/r/cli'])
    stop()
    expect(mocks.heard.has('shared-changed')).toBe(false)
  })
})
