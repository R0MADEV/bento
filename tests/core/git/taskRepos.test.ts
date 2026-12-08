// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => null) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

async function fresh() {
  vi.resetModules()
  return import('../../../src/core/git/taskRepos')
}

function storeAnswers(repos: string[] | null) {
  mocks.invoke.mockImplementation(async (cmd: string) => (cmd === 'task_repos_get' ? repos : null))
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
    storeAnswers(null)
    const repos = await fresh()
    await repos.loadTaskRepos()
    expect(repos.taskRepos()).toEqual(['/r/deitu', '/r/ivoz', '/r/aps', '/r/solo'])
    expect(saved()).toEqual([['/r/deitu', '/r/ivoz', '/r/aps', '/r/solo']])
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

  it('cambiar la lista la guarda en el almacén', async () => {
    storeAnswers(['/r/a'])
    const repos = await fresh()
    await repos.loadTaskRepos()
    repos.setTaskRepos(['/r/a', '/r/b'])
    expect(repos.taskRepos()).toEqual(['/r/a', '/r/b'])
    expect(saved()).toEqual([['/r/a', '/r/b']])
  })

  it('un repo añadido antes de que el almacén conteste no se pierde', async () => {
    let answer: (repos: string[]) => void = () => {}
    mocks.invoke.mockImplementation((cmd: string) =>
      cmd === 'task_repos_get' ? new Promise(resolve => { answer = resolve }) : Promise.resolve(null))
    const repos = await fresh()
    const loading = repos.loadTaskRepos()
    repos.setTaskRepos(['/r/nuevo'])
    answer(['/r/a'])
    await loading
    expect(repos.taskRepos()).toEqual(['/r/a', '/r/nuevo'])
    expect(saved().at(-1)).toEqual(['/r/a', '/r/nuevo'])
  })

  it('lo pide una sola vez aunque lo pidan varios paneles', async () => {
    storeAnswers(['/r/a'])
    const repos = await fresh()
    await Promise.all([repos.loadTaskRepos(), repos.loadTaskRepos()])
    expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'task_repos_get')).toHaveLength(1)
  })
})
