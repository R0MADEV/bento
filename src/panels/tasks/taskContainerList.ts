import { invoke } from '@tauri-apps/api/core'
import { isRunning, taskContainers, type Container } from '../../core/docker/containers'
import type { Worktree } from '../../core/git/worktree'
import type { DetailLifecycle } from '../docker/containerDetail'
import { taskT } from './i18n'
import { stoppedReason } from './stoppedReason'
import { iconButton, note } from './tasksPanelHelpers'

function serviceOrName(container: Container): string {
  return container.service || container.name
}

// How often a shown list reads its containers again.
const POLL_MS = 3000

export interface TaskContainerListDeps {
  worktree: Worktree
  // The name a row shows for a container: its service, else its name.
  shortName?: (container: Container) => string
  openLogs: (container: Container, shortName: string) => void
  openTerminal: (container: Container, shortName: string) => void
  setLifecycle: (lifecycle: DetailLifecycle) => void
}

// The worktree's containers as they are now, each with its actions, read
// again while the list is shown.
export function taskContainerList(deps: TaskContainerListDeps): { element: HTMLElement; refresh: () => Promise<void> } {
  const element = document.createElement('div')
  element.className = 'tasks-container-list'
  const row = (container: Container, refresh: () => Promise<void>): HTMLElement[] => {
    const shortName = (deps.shortName ?? serviceOrName)(container)
    const running = isRunning(container)
    const line = document.createElement('div')
    line.className = 'tasks-ctr-row'
    const dot = Object.assign(document.createElement('span'), { className: `docker-dot ${running ? 'docker-up' : 'docker-down'}` })
    const label = Object.assign(document.createElement('span'), { className: 'tasks-ctr-name', textContent: shortName })
    const buttons = document.createElement('div')
    buttons.className = 'tasks-ctr-btns'
    const restart = iconButton(running ? 'power' : 'play', running ? taskT('restart') : taskT('start'), async () => {
      await invoke(running ? 'docker_restart' : 'docker_start', { id: container.name }).catch(() => {})
      void refresh()
    })
    const logs = iconButton('list', 'Logs', () => deps.openLogs(container, shortName))
    const terminal = iconButton('terminal', 'Terminal', () => deps.openTerminal(container, shortName))
    logs.disabled = !running
    terminal.disabled = !running
    buttons.append(restart, logs, terminal)
    line.append(dot, label, buttons)
    const why = running ? null : stoppedReason(container)
    return why ? [line, why] : [line]
  }
  const refresh = async (): Promise<void> => {
    const mine = await taskContainers(deps.worktree.path)
    element.replaceChildren()
    if (!mine.length) {
      element.appendChild(note(taskT('emptyContainers')))
      return
    }
    for (const container of mine) element.append(...row(container, refresh))
  }
  void refresh()
  let pollInterval: ReturnType<typeof setInterval> | null = setInterval(refresh, POLL_MS)
  const stopPoll = (): void => { if (pollInterval !== null) { clearInterval(pollInterval); pollInterval = null } }
  const resumePoll = (): void => { stopPoll(); void refresh(); pollInterval = setInterval(refresh, POLL_MS) }
  deps.setLifecycle({ pause: stopPoll, resume: resumePoll, dispose: stopPoll })
  return { element, refresh }
}
