// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))
vi.mock('../../../src/core/git/taskRepos', () => ({
  loadTaskRepos: vi.fn(async () => {}),
  taskRepos: () => ['/r/aps', '/r/deitu'],
  followTaskRepos: () => () => {},
}))

import { buildEnvironmentPicker, type EnvironmentChoice } from '../../../src/panels/http/httpEnvironmentPicker'

const environments = [
  { path: '/r/aps', branch: 'main', isMain: true, origin: 'task', services: [{ service: 'client', url: 'http://localhost:3000/aps/', base: 'http://localhost:3000' }] },
  { path: '/r/aps.worktrees/feat', branch: 'feat/login', isMain: false, origin: 'task', services: [
    { service: 'php-fpm', url: 'https://localhost:20223', base: 'https://localhost:20223' },
    { service: 'client', url: 'http://localhost:20225/aps/', base: 'http://localhost:20225' },
  ] },
  { path: '/r/aps.worktrees/APS-1066', branch: 'APS-1066', isMain: false, origin: 'review', services: [] },
]

type Env = typeof environments[number]

// What the core answers: the environment and service named, else the first.
function answer(cmd: string, args: Record<string, unknown>): unknown {
  if (cmd === 'http_environments') return environments
  if (cmd !== 'http_choose') return null
  const listed = args.environments as Env[]
  const environment = listed.find(each => each.path === args.environment) ?? listed[0] ?? null
  const services = environment?.services ?? []
  const service = services.find(each => each.service === args.service) ?? services[0] ?? null
  return { environment, service }
}

async function picker(onChange = vi.fn()) {
  const built = buildEnvironmentPicker({ storageKey: 'bento.http.test', initialProject: '/r/aps', onChange })
  document.body.append(built.element)
  await built.refresh()
  const [project, environment, service] = Array.from(built.element.querySelectorAll('select'))
  return { built, project, environment, service, onChange }
}

describe('HTTP environment picker', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.replaceChildren()
    invokeMock.mockReset()
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => answer(cmd, args))
  })

  it('lists main, Tasks\' and Tech Review\'s worktrees in their groups, a stopped one said so', async () => {
    const { environment } = await picker()
    expect(invokeMock).toHaveBeenCalledWith('http_environments', { repo: '/r/aps' })
    const groups = Array.from(environment.querySelectorAll('optgroup')).map(group => group.label)
    expect(groups).toEqual(['Main', 'Tasks', 'Tech Review'])
    const labels = Array.from(environment.querySelectorAll('option')).map(option => option.textContent)
    expect(labels).toEqual(['main', 'feat/login', 'APS-1066 (stopped)'])
  })

  it('starts on main and its first service', async () => {
    const { built } = await picker()
    const choice: EnvironmentChoice = built.choice()
    expect(choice.project).toBe('/r/aps')
    expect(choice.environment?.path).toBe('/r/aps')
    expect(choice.service?.base).toBe('http://localhost:3000')
  })

  it('keeps the service by its name when the environment changes, and tells', async () => {
    const { environment, onChange, built } = await picker()
    environment.value = '/r/aps.worktrees/feat'
    environment.dispatchEvent(new Event('change'))
    await vi.waitFor(() => expect(built.choice().service?.base).toBe('http://localhost:20225'))
    expect(invokeMock).toHaveBeenCalledWith('http_choose', { environments, environment: '/r/aps.worktrees/feat', service: 'client' })
    const last = onChange.mock.calls.at(-1)?.[0] as EnvironmentChoice
    expect(last.environment?.path).toBe('/r/aps.worktrees/feat')
    expect(localStorage.getItem('bento.http.test.environment')).toBe('/r/aps.worktrees/feat')
  })

  it('remembers the environment and service picked last', async () => {
    localStorage.setItem('bento.http.test.environment', '/r/aps.worktrees/feat')
    localStorage.setItem('bento.http.test.service', 'php-fpm')
    const { built, service } = await picker()
    expect(built.choice().service?.base).toBe('https://localhost:20223')
    expect(service.value).toBe('php-fpm')
  })

  it('an environment with nothing running has no service to call', async () => {
    const { environment, service, built } = await picker()
    environment.value = '/r/aps.worktrees/APS-1066'
    environment.dispatchEvent(new Event('change'))
    await vi.waitFor(() => expect(built.choice().service).toBeNull())
    expect(service.disabled).toBe(true)
  })

  it('another project lists its own environments', async () => {
    const { project } = await picker()
    project.value = '/r/deitu'
    project.dispatchEvent(new Event('change'))
    await vi.waitFor(() => expect(invokeMock).toHaveBeenCalledWith('http_environments', { repo: '/r/deitu' }))
  })
})
