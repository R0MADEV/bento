import { invoke } from '@tauri-apps/api/core'
import { t as i18nT } from '../../i18n'
import { icon } from '../../ui/helpers/icons'
import type { ApiCollection } from '../../generated/bindings/ApiCollection'
import type { ApiEndpoint } from '../../generated/bindings/ApiEndpoint'
import type { ApiSpec } from '../../generated/bindings/ApiSpec'

// The project's collections, as the daemon keeps them (`http_collections`),
// shared by main and its worktrees: each endpoint at its path, sent to the
// environment picked. Searching, folding, renaming and removing them.

/** Where this browser kept collections before the daemon did. */
export const LEGACY_KEY = 'bento.http.collections'
const COLLAPSED_KEY = 'bento.http.collapsed'

export interface CollectionListDeps {
  onPick: (endpoint: ApiEndpoint) => void
}

export interface CollectionList {
  element: HTMLElement
  load: (project: string) => Promise<void>
  saveSpec: (spec: ApiSpec) => Promise<void>
}

type Change = 'collection_save' | 'collections_migrate' | 'collection_remove' | 'collection_rename'

function readCollapsed(): Set<string> {
  try { return new Set<string>(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? '[]')) } catch { return new Set() }
}

function matches(endpoint: ApiEndpoint, query: string): boolean {
  if (!query) return true
  return `${endpoint.method} ${endpoint.path} ${endpoint.summary}`.toLowerCase().includes(query)
}

export function buildCollectionList(deps: CollectionListDeps): CollectionList {
  const element = Object.assign(document.createElement('div'), { className: 'http-collections' })
  const search = Object.assign(document.createElement('input'), { className: 'http-col-search', placeholder: i18nT('http.searchEndpoints'), spellcheck: false })
  const list = Object.assign(document.createElement('div'), { className: 'http-col-list' })
  element.append(search, list)
  search.addEventListener('keydown', e => e.stopPropagation())

  let project = ''
  let collections: ApiCollection[] = []
  const collapsed = readCollapsed()

  const change = async (kind: Change, data: string, name: string | null = null): Promise<void> => {
    if (!project) return
    collections = await invoke<ApiCollection[]>('http_collections_change', { project, change: kind, data, name }).catch(() => collections)
    render()
  }

  const rename = (collection: ApiCollection, nameEl: HTMLElement): void => {
    const input = Object.assign(document.createElement('input'), { className: 'http-col-rename', value: collection.name })
    nameEl.replaceWith(input)
    input.focus()
    input.select()
    input.addEventListener('click', e => e.stopPropagation())
    input.addEventListener('keydown', e => {
      e.stopPropagation()
      if (e.key === 'Enter') input.blur()
      if (e.key === 'Escape') { input.value = collection.name; input.blur() }
    })
    input.addEventListener('blur', () => { void change('collection_rename', collection.id, input.value) })
  }

  const header = (collection: ApiCollection, open: boolean): HTMLElement => {
    const row = Object.assign(document.createElement('div'), { className: 'http-col-header' })
    const chevron = Object.assign(document.createElement('span'), { className: `http-col-chevron${open ? ' open' : ''}` })
    chevron.innerHTML = icon('chevron')
    const name = Object.assign(document.createElement('span'), { className: 'http-col-name', textContent: `${collection.name} (${collection.endpoints.length})`, title: i18nT('http.doubleClickToRename') })
    name.addEventListener('dblclick', e => { e.stopPropagation(); rename(collection, name) })
    const del = Object.assign(document.createElement('span'), { className: 'http-col-del', title: i18nT('http.removeCollection') })
    del.innerHTML = icon('x')
    del.addEventListener('click', e => { e.stopPropagation(); void change('collection_remove', collection.id) })
    row.append(chevron, name, del)
    row.addEventListener('click', () => {
      if (collapsed.has(collection.id)) collapsed.delete(collection.id)
      else collapsed.add(collection.id)
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]))
      render()
    })
    return row
  }

  const endpointRow = (endpoint: ApiEndpoint): HTMLElement => {
    const item = Object.assign(document.createElement('button'), { className: 'http-ep', title: `${endpoint.method} ${endpoint.path}` })
    const method = Object.assign(document.createElement('span'), { className: `http-ep-method ${endpoint.method.toLowerCase().replace(/[^a-z]/g, '')}`, textContent: endpoint.method })
    const name = Object.assign(document.createElement('span'), { className: 'http-ep-name', textContent: endpoint.summary || endpoint.path })
    item.append(method, name)
    item.addEventListener('click', () => deps.onPick(endpoint))
    return item
  }

  function render(): void {
    const query = search.value.trim().toLowerCase()
    const rows: HTMLElement[] = []
    for (const collection of collections) {
      const shown: ApiEndpoint[] = []
      for (const endpoint of collection.endpoints) {
        if (matches(endpoint, query)) shown.push(endpoint)
      }
      if (query && shown.length === 0) continue
      // A search opens every collection it finds something in.
      const open = query ? true : !collapsed.has(collection.id)
      rows.push(header(collection, open))
      if (!open) continue
      for (const endpoint of shown) rows.push(endpointRow(endpoint))
    }
    if (collections.length === 0) rows.push(Object.assign(document.createElement('div'), { className: 'http-col-empty', textContent: i18nT('http.noCollections') }))
    list.replaceChildren(...rows)
  }
  search.addEventListener('input', render)

  // Those this browser kept, brought to the project opened first, once.
  const migrateLegacy = async (): Promise<void> => {
    const legacy = localStorage.getItem(LEGACY_KEY)
    if (!legacy) return
    await change('collections_migrate', legacy)
    localStorage.removeItem(LEGACY_KEY)
  }

  const load = async (next: string): Promise<void> => {
    project = next
    collections = project ? await invoke<ApiCollection[]>('http_collections', { project }).catch(() => []) : []
    render()
    await migrateLegacy()
  }

  const saveSpec = (spec: ApiSpec): Promise<void> => change('collection_save', JSON.stringify(spec))

  return { element, load, saveSpec }
}
