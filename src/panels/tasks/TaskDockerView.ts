import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Container } from '../../core/docker/containers'
import type { Worktree } from '../../core/git/worktree'
import { buildTaskDevcontainerView } from './TaskDevcontainerView'
import { icon } from '../../ui/helpers/icons'
import type { IsolateResult } from '../../generated/bindings/IsolateResult'
import type { DockerError } from '../../generated/bindings/DockerError'
import { buildSubHead, iconButton, note } from './tasksPanelHelpers'
import { renderContainerLogs, renderContainerTerminal, type DetailLifecycle } from '../docker/containerDetail'
import { taskT } from './i18n'
import { taskUrlList } from './taskUrlList'
import { taskRoutesSection } from './taskRoutes'
import type { LogLine } from '../../generated/bindings/LogLine'
import { appendKept } from '../docker/logTail'
import { taskContainerList } from './taskContainerList'
import { ownNamesNote } from './taskPageChecks'

// What the core answers for a worktree without a compose.
const NO_COMPOSE: DockerError = 'no-compose'
const MAIN_CHECKOUT: DockerError = 'main-checkout'

// How far back the stack's log is read, at once and when followed.
const STACK_LOG_LINES = 500
const LIVE_LOG_LINES = 200

interface TaskDockerViewOptions {
  showDetail: (...nodes: HTMLElement[]) => void
  resetDetail: () => void
  setLifecycle: (lifecycle: DetailLifecycle) => void
}

// What an environment refused for a reason of its own says, instead of an error.
function hintOf(message: string): string | null {
  if (message === NO_COMPOSE) return taskT('noCompose')
  if (message === MAIN_CHECKOUT) return taskT('mainCheckout')
  return null
}

export function createTaskDockerView(options: TaskDockerViewOptions) {
  const showContainerLogs = (container: Container, shortName: string, goBack: () => void): void => {
    options.resetDetail()
    const wrap = document.createElement('div')
    wrap.className = 'tasks-term-wrap'
    const body = document.createElement('div')
    body.className = 'tasks-logs-body'
    wrap.append(buildSubHead(shortName, goBack), body)
    options.showDetail(wrap)
    options.setLifecycle(renderContainerLogs(container, body))
  }

  const showContainerTerminal = async (container: Container, shortName: string, goBack: () => void): Promise<void> => {
    options.resetDetail()
    const wrap = document.createElement('div')
    wrap.className = 'tasks-term-wrap'
    const body = document.createElement('div')
    body.className = 'tasks-term-body'
    wrap.append(buildSubHead(shortName, goBack), body)
    options.showDetail(wrap)
    options.setLifecycle(await renderContainerTerminal(container, body, goBack))
  }

  const showStackLogs = (worktree: Worktree, worktreeDirectory: string, goBack: () => void): void => {
    options.resetDetail()
    const wrap = document.createElement('div')
    wrap.className = 'tasks-term-wrap'
    const logsBody = document.createElement('div')
    logsBody.className = 'tasks-logs-body'
    let live = false
    let resumeLive = false
    let disposed = false
    let streamGeneration = 0
    let unlisten: (() => void) | null = null
    const event = `docker-compose-logs-${worktreeDirectory}`
    const output = document.createElement('pre')
    output.className = 'docker-logs'

    const stopLiveStream = (): void => {
      if (!live) return
      live = false
      streamGeneration += 1
      liveButton.innerHTML = icon('play')
      liveButton.title = taskT('followLiveLogs')
      liveButton.classList.remove('active')
      invoke('docker_compose_logs_stop', { worktreePath: worktree.path }).catch(() => {})
      unlisten?.()
      unlisten = null
    }
    const stopLive = (): void => {
      resumeLive = false
      stopLiveStream()
    }
    const startLive = async (): Promise<void> => {
      if (disposed || live) return
      const generation = ++streamGeneration
      live = true
      liveButton.innerHTML = icon('stop')
      liveButton.title = taskT('stopFollowingLogs')
      liveButton.classList.add('active')
      output.textContent = ''
      try {
        // Listening first: the last lines come as soon as it starts.
        const stopListening = await listen<LogLine[]>(event, eventData => {
          for (const line of eventData.payload) appendKept(output, line.text)
        })
        const isLeft = disposed || !live || generation !== streamGeneration
        if (isLeft) { stopListening(); return }
        unlisten = stopListening
        await invoke('docker_compose_logs_follow', { worktreePath: worktree.path, tail: LIVE_LOG_LINES })
      } catch (error) {
        output.textContent = String(error)
      }
    }

    const liveButton = iconButton('play', taskT('followLiveLogs'), () => live ? stopLive() : void startLive())
    const refreshButton = iconButton('refresh', taskT('reload'), () => {
      if (live) {
        stopLive()
        void startLive()
        return
      }
      output.textContent = taskT('loading')
      invoke<string>('docker_compose_logs', { worktreePath: worktree.path, tail: STACK_LOG_LINES })
        .catch(() => '')
        .then(result => { output.textContent = result || taskT('noLogs') })
    })
    const header = document.createElement('div')
    header.className = 'docker-logs-head'
    header.append(Object.assign(document.createElement('span'), { textContent: taskT('stackLogs') }), liveButton, refreshButton)
    logsBody.append(header, output)
    wrap.append(buildSubHead(taskT('stackLogs'), goBack), logsBody)
    options.showDetail(wrap)
    options.setLifecycle({
      pause: () => { resumeLive = live; stopLiveStream() },
      resume: () => { if (resumeLive && !disposed) { resumeLive = false; void startLive() } },
      dispose: () => { disposed = true; resumeLive = false; stopLiveStream() },
    })
    void startLive()
  }

  const show = (result: IsolateResult, worktree: Worktree): void => {
    options.resetDetail()
    const worktreeDirectory = result.stack
    const wrap = document.createElement('div')
    wrap.className = 'tasks-docker-detail'
    const status = Object.assign(document.createElement('span'), { className: 'tasks-compose-status' })
    const up = iconButton('play', taskT('startStack'), async () => {
      up.disabled = true
      status.textContent = taskT('starting')
      await invoke('docker_compose_up', { worktreePath: worktree.path }).catch(error => { status.textContent = String(error) })
      up.disabled = false
      if (status.textContent === taskT('starting')) status.textContent = ''
    })
    const down = iconButton('stop', taskT('stopStack'), async () => {
      down.disabled = true
      status.textContent = taskT('stopping')
      await invoke('docker_compose_down', { worktreePath: worktree.path }).catch(error => { status.textContent = String(error) })
      down.disabled = false
      if (status.textContent === taskT('stopping')) status.textContent = ''
    })
    const stackLogs = iconButton('list', taskT('stackLogs'), () => showStackLogs(worktree, worktreeDirectory, () => show(result, worktree)))
    const controls = document.createElement('div')
    controls.className = 'tasks-compose-controls'
    controls.append(up, down, stackLogs, status)
    wrap.appendChild(controls)

    if (result.sharedHost?.length) wrap.appendChild(note(taskT('sharedHostNetwork', { services: result.sharedHost.join(', ') }), 'db-detail-error'))
    if (result.urls.length) wrap.appendChild(taskUrlList(result.urls, worktree))
    wrap.appendChild(ownNamesNote(worktree))
    wrap.appendChild(taskRoutesSection(worktree))

    const back = (): void => show(result, worktree)
    const containers = taskContainerList({
      worktree,
      openLogs: (container, shortName) => showContainerLogs(container, shortName, back),
      openTerminal: (container, shortName) => void showContainerTerminal(container, shortName, back),
      setLifecycle: options.setLifecycle,
    })
    wrap.appendChild(containers.element)
    options.showDetail(wrap)
  }

  const isolate = async (worktree: Worktree): Promise<void> => {
    options.resetDetail()
    try {
      show(await invoke<IsolateResult>('docker_compose_isolate', { worktreePath: worktree.path }), worktree)
    } catch (error) {
      const message = String(error)
      const hint = hintOf(message)
      if (hint) {
        options.showDetail(note(hint, 'db-detail-hint'))
        return
      }
      options.showDetail(note(message, 'db-detail-error'))
    }
  }

  // Devcontainer projects are launched by VS Code, not bento: we only *prepare*
  // the worktree (isolated compose) and point the user to "Reopen in Container".
  const { showDevcontainer, prepareDevcontainer, showDevcontainerUrls } =
    buildTaskDevcontainerView({
      showDetail: options.showDetail,
      resetDetail: options.resetDetail,
      setLifecycle: options.setLifecycle,
      openLogs: showContainerLogs,
      openTerminal: (container, shortName, goBack) => void showContainerTerminal(container, shortName, goBack),
    })


  return { isolate, show, showDevcontainer, prepareDevcontainer, showDevcontainerUrls }
}
