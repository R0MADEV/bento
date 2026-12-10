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

describe('los repositorios de Tasks, compartidos con la CLI', () => {
  beforeEach(() => {
    localStorage.clear()
    mocks.invoke.mockReset()
  })

  it('usa lo que hay en el almacén y no toca lo del navegador', async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify(['/viejo']))
    storeAnswers(['/r/deitu'])
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual(['/r/deitu'])
    expect(saved()).toEqual([])
    expect(localStorage.getItem('bento.tasks.repos.p1')).toBe(JSON.stringify(['/viejo']))
  })

  it('la primera vez junta las listas de todos los paneles y las guarda, sin borrarlas del navegador', async () => {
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

  it('un panel con su lista ya escrita no aporta su repo suelto antiguo', async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify([]))
    localStorage.setItem('bento.tasks.repo.p1', '/r/borrado')
    storeAnswers(null)
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual([])
  })

  it('si el almacén no contesta, enseña lo del navegador pero no escribe nada', async () => {
    localStorage.setItem('bento.tasks.repos.p1', JSON.stringify(['/r/deitu']))
    mocks.invoke.mockRejectedValue(new Error('sin backend'))
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual(['/r/deitu'])
    expect(saved()).toEqual([])
  })

  // La regla (sin barra final, sin repetidos) y la escritura son del core, las mismas que
  // usa la CLI: la app enseña la lista que el core dice que queda.
  it('añadir y quitar lo hace el core, y la lista es la que él dice', async () => {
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

  it('un repo añadido antes de que el almacén conteste espera a la carga, y no se pierde', async () => {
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

  it('si el core no contesta al añadir, la lista se queda como estaba', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'task_repos_get') return ['/r/a']
      throw new Error('sin backend')
    })
    const repos = await fresh()
    await repos.loadTaskRepos()

    await repos.addTaskRepo('/r/b')
    expect(repos.taskRepos()).toEqual(['/r/a'])
  })

  it('lo pide una sola vez aunque lo pidan varios paneles', async () => {
    storeAnswers(['/r/a'])
    const repos = await fresh()
    await Promise.all([repos.loadTaskRepos(), repos.loadTaskRepos()])
    expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'task_repos_get')).toHaveLength(1)
  })

  // The CLI, or the phone through the daemon, changed the list: the daemon says so
  // (`shared.changed`) and the app reads it again instead of showing an old one.
  it('cuando otro cliente cambia la lista, la vuelve a leer y avisa', async () => {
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
