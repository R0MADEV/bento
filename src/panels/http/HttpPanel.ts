import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import { icon } from '../../ui/helpers/icons'
import type { ApiSpec } from '../../generated/bindings/ApiSpec'
import { buildCollectionList } from './httpCollectionList'
import { buildEnvironmentPicker, type EnvironmentChoice } from './httpEnvironmentPicker'
import { buildRequestView } from './httpRequestView'

// The HTTP client: on the left, where requests go (a project, main or one of
// its worktrees, a service) and the project's collections; on the right, the
// request and its response. An endpoint is a path: sent to the environment
// picked, and moved with the request when another one is picked.

let httpCounter = 0

export function createHttpPanel(panelId = '', projectPath = '') {
  const id = panelId || `http-${++httpCounter}`
  const root = Object.assign(document.createElement('div'), { className: 'http-panel' })
  const request = buildRequestView(id)

  const cs = createCollapsibleSidebar({
    storageKey: 'bento.http.sidebar',
    title: i18nT('http.title'),
    defaultWidth: 280,
    minWidth: 200,
    minRemaining: 360,
    container: root,
  })
  const discoverBtn = Object.assign(document.createElement('button'), { className: 'http-discover', type: 'button', title: i18nT('http.discoverApi') })
  discoverBtn.innerHTML = icon('search')
  const apiStatus = Object.assign(document.createElement('div'), { className: 'http-api-status' })
  root.append(cs.element, cs.resizer, request.element)

  // The base requests are sent to now, and the services already looked at.
  let base = ''
  let project = ''
  const looked = new Set<string>()

  // An endpoint's path at the environment picked, joined by the core.
  const collections = buildCollectionList({
    onPick: endpoint => {
      void invoke<string>('http_join', { base, path: endpoint.path }).then(url => {
        request.fill({ method: endpoint.method, url, headers: endpoint.headers, body: endpoint.body })
      })
    },
  })

  const showFound = (spec: ApiSpec): void => {
    apiStatus.textContent = i18nT('http.apiFound', { title: spec.title, count: spec.endpoints.length })
  }

  // The service's API, looked for where frameworks serve it and saved as a
  // collection of the project. On its own, once per service and quietly;
  // asked for, always, saying when there is none.
  const discover = async (url: string, asked: boolean): Promise<void> => {
    looked.add(url)
    if (asked) apiStatus.textContent = i18nT('http.searchingApi')
    const spec = await invoke<ApiSpec | null>('http_discover', { url }).catch(() => null)
    if (spec) {
      await collections.saveSpec(spec)
      showFound(spec)
      return
    }
    if (asked) apiStatus.textContent = i18nT('http.noApiFound')
  }

  const onChoice = (choice: EnvironmentChoice): void => {
    const nextBase = choice.service?.base ?? ''
    if (base && nextBase && base !== nextBase) {
      // The request written moves with it, its path kept (the core's `rebase`).
      void invoke<string>('http_rebase', { url: request.url.value, from: base, to: nextBase }).then(url => {
        request.url.value = url
        request.save()
      })
    }
    base = nextBase
    if (choice.project !== project) {
      project = choice.project
      void collections.load(project)
    }
    discoverBtn.disabled = choice.service === null
    const serviceUrl = choice.service?.url
    if (serviceUrl && !looked.has(serviceUrl)) void discover(serviceUrl, false)
  }

  const picker = buildEnvironmentPicker({ storageKey: `bento.http.${id}`, initialProject: projectPath, onChange: onChoice })
  cs.actions.append(discoverBtn)
  cs.list.append(picker.element, apiStatus, collections.element)

  discoverBtn.addEventListener('click', () => {
    const serviceUrl = picker.choice().service?.url
    if (serviceUrl) void discover(serviceUrl, true)
  })

  // A spec by its address, for a service whose API was not found on its own.
  request.importBtn.addEventListener('click', () => {
    const specUrl = request.url.value.trim()
    if (!specUrl) return
    request.importBtn.textContent = '…'
    invoke<ApiSpec>('http_import', { url: specUrl })
      .then(async spec => { await collections.saveSpec(spec); showFound(spec) })
      .catch(err => request.showStatus(i18nT('http.importFailed', { error: String(err) }), 'err'))
      .finally(() => { request.importBtn.textContent = i18nT('http.importOpenapi') })
  })

  void picker.refresh()

  return {
    element: root,
    fit: () => {},
    focus: () => request.focus(),
    dispose: () => {
      request.dispose()
      picker.dispose()
    },
  }
}
