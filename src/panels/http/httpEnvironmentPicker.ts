import { invoke } from '@tauri-apps/api/core'
import { t as i18nT } from '../../i18n'
import { folderName } from '../../core/folderName'
import { followTaskRepos, loadTaskRepos, taskRepos } from '../../core/git/taskRepos'
import { icon } from '../../ui/helpers/icons'
import type { HttpChoice } from '../../generated/bindings/HttpChoice'
import type { HttpEnvironment } from '../../generated/bindings/HttpEnvironment'
import type { HttpService } from '../../generated/bindings/HttpService'

// Where the HTTP client sends its requests: a project, one of its
// environments (main, or a worktree of Tasks or Tech Review, as the core
// lists them with `http.environments`) and one of that environment's services.
// Each choice is remembered per panel.

export interface EnvironmentChoice {
  project: string
  environment: HttpEnvironment | null
  service: HttpService | null
}

export interface EnvironmentPickerDeps {
  storageKey: string
  initialProject: string
  onChange: (choice: EnvironmentChoice) => void
}

export interface EnvironmentPicker {
  element: HTMLElement
  refresh: () => Promise<void>
  choice: () => EnvironmentChoice
  dispose: () => void
}

const GROUPS: { label: () => string; holds: (environment: HttpEnvironment) => boolean }[] = [
  { label: () => i18nT('http.mainGroup'), holds: environment => environment.isMain },
  { label: () => i18nT('http.tasksGroup'), holds: environment => !environment.isMain && environment.origin === 'task' },
  { label: () => i18nT('http.reviewGroup'), holds: environment => !environment.isMain && environment.origin === 'review' },
]

function labelOf(environment: HttpEnvironment): string {
  const name = environment.branch ?? folderName(environment.path)
  if (environment.services.length > 0) return name
  return i18nT('http.stopped', { name })
}

function field(label: string, control: HTMLElement): HTMLElement {
  const wrap = Object.assign(document.createElement('label'), { className: 'http-env-field' })
  wrap.append(Object.assign(document.createElement('span'), { className: 'http-env-label', textContent: label }), control)
  return wrap
}

export function buildEnvironmentPicker(deps: EnvironmentPickerDeps): EnvironmentPicker {
  const key = (name: string): string => `${deps.storageKey}.${name}`
  const element = Object.assign(document.createElement('div'), { className: 'http-envs' })
  const projectSelect = Object.assign(document.createElement('select'), { className: 'http-env-select' })
  const environmentSelect = Object.assign(document.createElement('select'), { className: 'http-env-select' })
  const serviceSelect = Object.assign(document.createElement('select'), { className: 'http-env-select' })
  const refreshBtn = Object.assign(document.createElement('button'), { className: 'http-env-refresh', type: 'button', title: i18nT('http.refreshEnvironments') })
  refreshBtn.innerHTML = icon('refresh')
  element.append(
    field(i18nT('http.project'), projectSelect),
    field(i18nT('http.environment'), environmentSelect),
    field(i18nT('http.service'), serviceSelect),
    refreshBtn,
  )

  let project = localStorage.getItem(key('project')) || deps.initialProject
  let environments: HttpEnvironment[] = []
  let environment: HttpEnvironment | null = null
  let service: HttpService | null = null

  const choice = (): EnvironmentChoice => ({ project, environment, service })
  const tell = (): void => deps.onChange(choice())

  const renderProjects = (): void => {
    const listed = [...taskRepos()]
    if (project && !listed.includes(project)) listed.push(project)
    const options: HTMLOptionElement[] = []
    for (const repo of listed) options.push(Object.assign(document.createElement('option'), { value: repo, textContent: folderName(repo) }))
    projectSelect.replaceChildren(...options)
    projectSelect.value = project
  }

  const renderServices = (): void => {
    const options: HTMLOptionElement[] = []
    for (const each of environment?.services ?? []) {
      options.push(Object.assign(document.createElement('option'), { value: each.service, textContent: `${each.service} · ${each.base}` }))
    }
    if (options.length === 0) options.push(Object.assign(document.createElement('option'), { value: '', textContent: i18nT('http.noServices') }))
    serviceSelect.replaceChildren(...options)
    serviceSelect.disabled = service === null
    serviceSelect.value = service?.service ?? ''
  }

  const renderEnvironments = (): void => {
    const groups: HTMLOptGroupElement[] = []
    for (const group of GROUPS) {
      const optgroup = Object.assign(document.createElement('optgroup'), { label: group.label() })
      for (const member of environments) {
        if (!group.holds(member)) continue
        optgroup.append(Object.assign(document.createElement('option'), { value: member.path, textContent: labelOf(member) }))
      }
      if (optgroup.children.length > 0) groups.push(optgroup)
    }
    environmentSelect.replaceChildren(...groups)
    environmentSelect.value = environment?.path ?? ''
  }

  // Which environment and service are picked is the core's
  // (`http_request::choose`): the ones named, else the first of each.
  const pick = async (path: string | null, name: string | null): Promise<void> => {
    const empty: HttpChoice = { environment: null, service: null }
    const picked = await invoke<HttpChoice>('http_choose', { environments, environment: path, service: name }).catch(() => empty)
    environment = picked.environment
    service = picked.service
    if (environment) localStorage.setItem(key('environment'), environment.path)
    if (service) localStorage.setItem(key('service'), service.service)
    renderEnvironments()
    renderServices()
  }
  const wantedService = (): string | null => service?.service ?? localStorage.getItem(key('service'))

  const refresh = async (): Promise<void> => {
    await loadTaskRepos().catch(() => {})
    renderProjects()
    environments = project ? await invoke<HttpEnvironment[]>('http_environments', { repo: project }).catch(() => []) : []
    await pick(environment?.path ?? localStorage.getItem(key('environment')), wantedService())
    tell()
  }

  projectSelect.addEventListener('change', () => {
    project = projectSelect.value
    localStorage.setItem(key('project'), project)
    environment = null
    localStorage.removeItem(key('environment'))
    void refresh()
  })
  environmentSelect.addEventListener('change', () => { void pick(environmentSelect.value, wantedService()).then(tell) })
  serviceSelect.addEventListener('change', () => { void pick(environment?.path ?? null, serviceSelect.value).then(tell) })
  refreshBtn.addEventListener('click', () => { void refresh() })
  const stopFollowing = followTaskRepos(renderProjects)

  return { element, refresh, choice, dispose: stopFollowing }
}
