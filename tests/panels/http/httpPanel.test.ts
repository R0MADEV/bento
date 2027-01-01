// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))
vi.mock('../../../src/core/git/taskRepos', () => ({
  loadTaskRepos: vi.fn(async () => {}),
  taskRepos: () => ['/r/aps'],
  followTaskRepos: () => () => {},
}))

import { createHttpPanel } from '../../../src/panels/http/HttpPanel'

const environments = [
  { path: '/r/aps', branch: 'main', isMain: true, origin: 'task', services: [{ service: 'client', url: 'http://localhost:3000/aps/', base: 'http://localhost:3000' }] },
  { path: '/r/aps.worktrees/feat', branch: 'feat', isMain: false, origin: 'task', services: [{ service: 'client', url: 'http://localhost:20225/aps/', base: 'http://localhost:20225' }] },
]
const users = { method: 'GET', path: '/aps/api/users', summary: 'List users', body: '', headers: '' }
const spec = { title: 'APS', specUrl: 'http://localhost:3000/aps/api/docs.json', endpoints: [users] }

function answer(cmd: string, args: Record<string, unknown>): unknown {
  if (cmd === 'http_environments') return environments
  if (cmd === 'http_collections') return [{ id: 'col-aps', name: 'APS', source: '/aps/api/docs.json', endpoints: [users] }]
  if (cmd === 'http_discover') return args.url === 'http://localhost:3000/aps/' ? spec : null
  if (cmd === 'http_collections_change') return [{ id: 'col-aps', name: 'APS', source: '/aps/api/docs.json', endpoints: [users] }]
  if (cmd === 'http_choose') {
    const listed = args.environments as typeof environments
    const environment = listed.find(each => each.path === args.environment) ?? listed[0]
    return { environment, service: environment.services[0] }
  }
  if (cmd === 'http_join') return `${args.base}${args.path}`
  if (cmd === 'http_rebase') return String(args.url).replace(String(args.from), String(args.to))
  return null
}

async function panel() {
  const created = createHttpPanel('http-test', '/r/aps')
  document.body.append(created.element)
  await vi.waitFor(() => expect(created.element.querySelector('.http-ep')).not.toBeNull())
  return created.element
}

describe('HTTP panel', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.replaceChildren()
    invokeMock.mockReset()
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => answer(cmd, args))
  })

  it('sends an endpoint picked to the environment chosen', async () => {
    const root = await panel()
    ;(root.querySelector('.http-ep') as HTMLElement).click()
    const url = root.querySelector('.http-url') as HTMLInputElement
    await vi.waitFor(() => expect(url.value).toBe('http://localhost:3000/aps/api/users'))
    expect(invokeMock).toHaveBeenCalledWith('http_join', { base: 'http://localhost:3000', path: '/aps/api/users' })
    expect((root.querySelector('.http-method') as HTMLSelectElement).value).toBe('GET')
  })

  it('moves the request to another environment keeping its path', async () => {
    const root = await panel()
    ;(root.querySelector('.http-ep') as HTMLElement).click()
    const url = root.querySelector('.http-url') as HTMLInputElement
    await vi.waitFor(() => expect(url.value).toBe('http://localhost:3000/aps/api/users'))
    const environment = root.querySelectorAll('.http-env-select')[1] as HTMLSelectElement
    environment.value = '/r/aps.worktrees/feat'
    environment.dispatchEvent(new Event('change'))
    await vi.waitFor(() => expect(url.value).toBe('http://localhost:20225/aps/api/users'))
    expect(invokeMock).toHaveBeenCalledWith('http_rebase', { url: 'http://localhost:3000/aps/api/users', from: 'http://localhost:3000', to: 'http://localhost:20225' })
  })

  it('saves the API its service serves as the project\'s collection, found on its own', async () => {
    await panel()
    await vi.waitFor(() => expect(invokeMock).toHaveBeenCalledWith('http_collections_change', expect.objectContaining({ change: 'collection_save', data: JSON.stringify(spec) })))
    expect(invokeMock).toHaveBeenCalledWith('http_discover', { url: 'http://localhost:3000/aps/' })
  })
})
