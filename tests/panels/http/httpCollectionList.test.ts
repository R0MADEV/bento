// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { buildCollectionList, LEGACY_KEY } from '../../../src/panels/http/httpCollectionList'

const users = { method: 'GET', path: '/aps/api/users', summary: 'List users', body: '', headers: '' }
const login = { method: 'POST', path: '/aps/api/admin_login', summary: 'Log in', body: '{}', headers: '' }
const collections = [{ id: 'col-aps', name: 'APS', source: '/aps/api/docs.json', endpoints: [users, login] }]

describe('HTTP collections list', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.replaceChildren()
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(collections)
  })

  it('shows the project\'s collections and fills the request with the endpoint picked', async () => {
    const onPick = vi.fn()
    const list = buildCollectionList({ onPick })
    await list.load('/r/aps')
    expect(invokeMock).toHaveBeenCalledWith('http_collections', { project: '/r/aps' })
    const names = Array.from(list.element.querySelectorAll('.http-ep-name')).map(el => el.textContent)
    expect(names).toEqual(['List users', 'Log in'])
    ;(list.element.querySelectorAll('.http-ep')[1] as HTMLElement).click()
    expect(onPick).toHaveBeenCalledWith(login)
  })

  it('searches by method, path or summary', async () => {
    const list = buildCollectionList({ onPick: vi.fn() })
    await list.load('/r/aps')
    const search = list.element.querySelector('input') as HTMLInputElement
    search.value = 'login'
    search.dispatchEvent(new Event('input'))
    const names = Array.from(list.element.querySelectorAll('.http-ep-name')).map(el => el.textContent)
    expect(names).toEqual(['Log in'])
  })

  it('removes a collection through the daemon and shows what is left', async () => {
    const list = buildCollectionList({ onPick: vi.fn() })
    await list.load('/r/aps')
    invokeMock.mockResolvedValueOnce([])
    ;(list.element.querySelector('.http-col-del') as HTMLElement).click()
    await vi.waitFor(() => expect(list.element.querySelector('.http-col-empty')).not.toBeNull())
    expect(invokeMock).toHaveBeenCalledWith('http_collections_change', { project: '/r/aps', change: 'collection_remove', data: 'col-aps', name: null })
  })

  it('saves a spec found as the project\'s collection', async () => {
    const list = buildCollectionList({ onPick: vi.fn() })
    await list.load('/r/aps')
    const spec = { title: 'APS', specUrl: 'http://localhost:20225/aps/api/docs.json', endpoints: [users] }
    await list.saveSpec(spec)
    expect(invokeMock).toHaveBeenCalledWith('http_collections_change', { project: '/r/aps', change: 'collection_save', data: JSON.stringify(spec), name: null })
  })

  it('brings in the collections kept in this browser before, once', async () => {
    const legacy = [{ id: 'col-old', name: 'Old', endpoints: [{ method: 'GET', url: 'http://localhost:3000/x', summary: '', body: '', headers: '' }] }]
    localStorage.setItem(LEGACY_KEY, JSON.stringify(legacy))
    const list = buildCollectionList({ onPick: vi.fn() })
    await list.load('/r/aps')
    expect(invokeMock).toHaveBeenCalledWith('http_collections_change', { project: '/r/aps', change: 'collections_migrate', data: JSON.stringify(legacy), name: null })
    expect(localStorage.getItem(LEGACY_KEY)).toBeNull()
  })

  it('says how to get one when the project has none', async () => {
    invokeMock.mockResolvedValue([])
    const list = buildCollectionList({ onPick: vi.fn() })
    await list.load('/r/aps')
    expect(list.element.querySelector('.http-col-empty')).not.toBeNull()
  })
})
