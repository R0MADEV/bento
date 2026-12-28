// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown),
  repos: [] as string[],
  onChanged: null as null | (() => void),
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('../../../src/core/git/taskRepos', () => ({
  loadTaskRepos: async () => undefined,
  taskRepos: () => mocks.repos,
  followTaskRepos: (onChanged: () => void) => { mocks.onChanged = onChanged; return () => { mocks.onChanged = null } },
}))

import { buildReviewProjectSelect, projectName, startingRepo } from '../../../src/panels/review/reviewProject'

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
  mocks.repos = ['/r/deitu', '/r/ivozprovider']
  mocks.invoke.mockReset()
  mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === 'review_is_repo') return (args as { cwd: string }).cwd.startsWith('/r/')
    return undefined
  })
})

describe('startingRepo', () => {
  it('keeps the folder it was opened on when it is a repository', () => {
    expect(startingRepo({ candidate: '/r/otro', candidateIsRepo: true, saved: '/r/deitu', registered: mocks.repos })).toBe('/r/otro')
  })

  it('opens the remembered project when the folder is not a repository', () => {
    // The CLI started in the home folder showed "Sin archivos" and nothing to pick.
    expect(startingRepo({ candidate: '/home/me', candidateIsRepo: false, saved: '/r/ivozprovider', registered: mocks.repos })).toBe('/r/ivozprovider')
  })

  it('opens the first project when the remembered one is not registered', () => {
    expect(startingRepo({ candidate: '/home/me', candidateIsRepo: false, saved: '/gone', registered: mocks.repos })).toBe('/r/deitu')
  })

  it('leaves it as it was without registered projects', () => {
    expect(startingRepo({ candidate: '/home/me', candidateIsRepo: false, saved: '', registered: [] })).toBe('/home/me')
  })
})

describe('buildReviewProjectSelect', () => {
  it('lists the projects Tasks lists, with the one open selected', async () => {
    const select = buildReviewProjectSelect({ getRepoPath: () => '/r/ivozprovider', openRepo: vi.fn() })
    await select.refresh()
    const options = Array.from(select.element.options).map(option => [option.value, option.textContent])
    expect(options).toEqual([['/r/deitu', 'deitu'], ['/r/ivozprovider', 'ivozprovider']])
    expect(select.element.value).toBe('/r/ivozprovider')
  })

  it('shows a folder opened with the folder button besides the projects', async () => {
    const select = buildReviewProjectSelect({ getRepoPath: () => '/otra/app', openRepo: vi.fn() })
    await select.refresh()
    expect(select.element.value).toBe('/otra/app')
    expect(select.element.options).toHaveLength(3)
  })

  it('picking a project opens it in Review', async () => {
    const openRepo = vi.fn()
    const select = buildReviewProjectSelect({ getRepoPath: () => '/r/deitu', openRepo })
    await select.refresh()
    select.element.value = '/r/ivozprovider'
    select.element.dispatchEvent(new Event('change'))
    expect(openRepo).toHaveBeenCalledWith('/r/ivozprovider')
  })

  it('follows the list when another client changes it', async () => {
    const select = buildReviewProjectSelect({ getRepoPath: () => '/r/deitu', openRepo: vi.fn() })
    await select.refresh()
    mocks.repos = ['/r/deitu', '/r/ivozprovider', '/r/aps']
    mocks.onChanged?.()
    expect(select.element.options).toHaveLength(3)
    select.dispose()
    expect(mocks.onChanged).toBeNull()
  })

  it('starts on the remembered project when Review opened outside a repository', async () => {
    const openRepo = vi.fn()
    localStorage.setItem('bento.review.repo', '/r/ivozprovider')
    const select = buildReviewProjectSelect({ getRepoPath: () => '/home/me', openRepo })
    const started = await select.start()
    expect(started).toBe('/r/ivozprovider')
    expect(openRepo).toHaveBeenCalledWith('/r/ivozprovider')
  })

  it('does not reopen the folder it was already on', async () => {
    const openRepo = vi.fn()
    const select = buildReviewProjectSelect({ getRepoPath: () => '/r/deitu', openRepo })
    expect(await select.start()).toBe('/r/deitu')
    expect(openRepo).not.toHaveBeenCalled()
  })
})

describe("a project's name", () => {
  it('is the last part of its folder, whatever the slashes', () => {
    expect(projectName('/Users/me/work/deitu/')).toBe('deitu')
    expect(projectName('C:\\work\\ivoz')).toBe('ivoz')
    expect(projectName('solo')).toBe('solo')
  })
})
