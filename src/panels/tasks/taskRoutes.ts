import type { RouteProblem } from '../../generated/bindings/RouteProblem'
import { invoke } from '@tauri-apps/api/core'
import { changedRoute, editableRoutes, routeServices, sourceKey, withoutRoute, withRoute } from '../../core/web/routesEditor'
import type { RoutesView } from '../../generated/bindings/RoutesView'
import type { TaskPages } from '../../generated/bindings/TaskPages'
import type { WebRoute } from '../../generated/bindings/WebRoute'
import type { WorktreeRef } from '../../core/web/worktreeTab'
import { icon } from '../../ui/helpers/icons'
import { taskT } from './i18n'

// What the core calls a route without a service.
const SERVICE_PROBLEM = 'service'

// "Browser routes" of a task: which path of its stack's address leads to which
// service, as the core decided (`bento_docker::routes`) and where from; the
// user can give the project its own. This only paints: loading them may start
// the worktree's gateway, so it waits to be asked.
export function taskRoutesSection(worktree: WorktreeRef): HTMLElement {
  const section = document.createElement('div')
  section.className = 'tasks-routes'
  const head = document.createElement('div')
  head.className = 'tasks-routes-head'
  const title = Object.assign(document.createElement('span'), { className: 'tasks-routes-title', textContent: taskT('browserRoutes') })
  const body = document.createElement('div')
  body.className = 'tasks-routes-body'
  const show = textButton(taskT('showRoutes'), () => { void load() })
  head.append(title, show)
  section.append(head, body)

  const load = async (): Promise<void> => {
    show.disabled = true
    body.replaceChildren(line(taskT('loading')))
    const found = await invoke<TaskPages>('docker_task_pages', { path: worktree.path }).catch(() => null)
    show.disabled = false
    if (!found) {
      body.replaceChildren(line(taskT('routesNone')))
      return
    }
    paint(found.routes)
  }

  const paint = (view: RoutesView): void => {
    const rows: HTMLElement[] = [line(taskT(sourceKey(view.source)), 'tasks-routes-source')]
    for (const route of view.routes) rows.push(line(`${route.prefix} → ${route.service}`, 'tasks-routes-route'))
    if (view.separate.length) rows.push(line(`${taskT('routesSeparate')}: ${view.separate.join(', ')}`))
    const edit = textButton(taskT('editRoutes'), () => editor(view, editableRoutes(view)))
    rows.push(actions(edit))
    body.replaceChildren(...rows)
  }

  const editor = (view: RoutesView, routes: WebRoute[]): void => {
    const services = routeServices(view)
    const rows: HTMLElement[] = []
    for (let index = 0; index < routes.length; index++) {
      const change = (patch: Partial<WebRoute>): void => editor(view, changedRoute(routes, index, patch))
      rows.push(editorRow(routes[index], services, change, () => editor(view, withoutRoute(routes, index))))
    }
    const error = line('', 'tasks-routes-error')
    const add = textButton(taskT('addRoute'), () => editor(view, withRoute(routes, view)))
    const save = textButton(taskT('saveRoutes'), () => { void store(routes, error) })
    const detect = textButton(taskT('detectRoutes'), () => { void store([], error) })
    const cancel = textButton(taskT('cancel'), () => paint(view))
    rows.push(actions(add, save, detect, cancel), error)
    body.replaceChildren(...rows)
  }

  const store = async (routes: WebRoute[], error: HTMLElement): Promise<void> => {
    const failed = await invoke('web_routes_set', { folder: worktree.path, routes }).then(() => null, (problem: RouteProblem) => problem)
    if (failed) {
      error.textContent = failed.kind === SERVICE_PROBLEM ? taskT('routeProblemService') : taskT('routeProblemPath', { route: failed.prefix })
      return
    }
    await load()
  }

  return section
}

function editorRow(route: WebRoute, services: string[], onChange: (change: Partial<WebRoute>) => void, onRemove: () => void): HTMLElement {
  const row = document.createElement('div')
  row.className = 'tasks-routes-edit'
  const prefix = Object.assign(document.createElement('input'), { className: 'tasks-routes-prefix', value: route.prefix, spellcheck: false })
  prefix.addEventListener('change', () => onChange({ prefix: prefix.value.trim() }))
  const service = document.createElement('select')
  service.className = 'tasks-routes-service'
  for (const name of services) service.appendChild(Object.assign(document.createElement('option'), { value: name, textContent: name, selected: name === route.service }))
  service.addEventListener('change', () => onChange({ service: service.value }))
  const remove = document.createElement('button')
  remove.className = 'tasks-url-outside'
  remove.title = taskT('removeRoute')
  remove.innerHTML = icon('x')
  remove.addEventListener('click', onRemove)
  row.append(prefix, service, remove)
  return row
}

function line(text: string, className = 'tasks-routes-line'): HTMLElement {
  return Object.assign(document.createElement('div'), { className, textContent: text })
}

function textButton(text: string, onClick: () => void): HTMLButtonElement {
  const button = Object.assign(document.createElement('button'), { className: 'tasks-routes-btn', textContent: text })
  button.addEventListener('click', onClick)
  return button
}

function actions(...buttons: HTMLElement[]): HTMLElement {
  const row = document.createElement('div')
  row.className = 'tasks-routes-actions'
  row.append(...buttons)
  return row
}
