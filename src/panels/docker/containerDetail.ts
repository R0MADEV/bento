import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { errorLines } from '../../core/docker/logFilter'
import { askAi } from '../../ui/askAi'
import { createTerminalPanel } from '../terminal/TerminalPanel'
import { icon } from '../../ui/helpers/icons'
import type { Container } from '../../core/docker/containers'
import type { LogLine } from '../../generated/bindings/LogLine'
import { appendKept, LIVE_LOG_LINES } from './logTail'

export interface DetailLifecycle {
  pause: () => void
  resume: () => void
  dispose: () => void
}

const noOp = (): void => {}

function btn(name: string, title: string, onClick: () => void): HTMLButtonElement {
  const b = document.createElement('button')
  b.className = 'docker-action'
  b.title = title
  b.innerHTML = icon(name)
  b.addEventListener('click', e => { e.stopPropagation(); onClick() })
  return b
}

// Renders logs for a container into `target`. Live streaming can be paused while
// its panel is hidden without confusing that temporary pause with disposal.
export function renderContainerLogs(c: Container, target: HTMLElement): DetailLifecycle {
  const pre = document.createElement('pre')
  pre.className = 'docker-logs'
  let rawLogs = '', errorsOnly = false, live = false
  let unlisten: (() => void) | null = null
  let resumeLive = false
  let disposed = false
  let streamGeneration = 0

  const applyStatic = async (): Promise<void> => {
    pre.textContent = errorsOnly
      ? ((await errorLines(rawLogs)).join('\n') || i18nT('docker.noErrorsInTheLatestLogs'))
      : (rawLogs || i18nT('docker.noLogs'))
    pre.scrollTop = pre.scrollHeight
  }
  const loadStatic = async (): Promise<void> => {
    pre.textContent = i18nT('common.loading')
    try { rawLogs = await invoke<string>('docker_logs', { id: c.name, tail: 500 }) } catch (e) { rawLogs = String(e) }
    await applyStatic()
  }
  // Each line already says whether it is an error's, its trace included.
  let liveLines: LogLine[] = []
  const paintLine = (line: LogLine): void => {
    if (errorsOnly && !line.isError) return
    appendKept(pre, line.text)
  }
  // Kept to the same last lines as the screen, rebuilt now and then rather
  // than trimmed on every line.
  const keepLast = (): void => {
    const tooMany = liveLines.length > LIVE_LOG_LINES * 1.1
    if (!tooMany) return
    liveLines = liveLines.slice(-LIVE_LOG_LINES)
    let kept = ''
    for (const line of liveLines) kept += `${line.text}\n`
    rawLogs = kept
  }
  const onLine = (line: LogLine): void => {
    rawLogs += `${line.text}\n`
    liveLines.push(line)
    keepLast()
    paintLine(line)
  }
  const stopLiveStream = (): void => {
    if (!live) return
    live = false
    streamGeneration += 1
    liveBtn.innerHTML = icon('play'); liveBtn.title = i18nT('docker.followLiveLogs'); liveBtn.classList.remove('active')
    invoke('docker_logs_stop', { id: c.name }).catch(() => {})
    unlisten?.(); unlisten = null
  }
  const stopLive = (): void => {
    resumeLive = false
    stopLiveStream()
  }
  const startLive = async (): Promise<void> => {
    if (disposed || live) return
    const generation = ++streamGeneration
    live = true
    liveBtn.innerHTML = icon('stop'); liveBtn.title = i18nT('docker.stopFollowing'); liveBtn.classList.add('active')
    rawLogs = ''; liveLines = []; pre.textContent = ''
    try {
      // Listening first: the last lines come as soon as it starts.
      const stopListening = await listen<LogLine[]>(`docker-logs-${c.name}`, e => {
        for (const line of e.payload) onLine(line)
      })
      const isLeft = disposed || !live || generation !== streamGeneration
      if (isLeft) { stopListening(); return }
      unlisten = stopListening
      await invoke('docker_logs_follow', { id: c.name, tail: 200 })
    } catch (e) { pre.textContent = String(e) }
  }

  const liveBtn = btn('play', i18nT('docker.followLiveLogs'), () => live ? stopLive() : startLive())
  const errBtn = btn('alert', 'Solo errores', () => {
    errorsOnly = !errorsOnly; errBtn.classList.toggle('active', errorsOnly)
    if (!live) { void applyStatic(); return }
    pre.textContent = ''
    liveLines.forEach(paintLine)
  })
  const refreshBtn = btn('refresh', i18nT('common.reload'), () => { if (live) { stopLive(); startLive() } else loadStatic() })
  const sendToAi = async (): Promise<void> => {
    const sel = window.getSelection()?.toString().trim()
    const content = (sel || (await errorLines(rawLogs)).join('\n') || rawLogs).slice(-16000)
    if (content.trim()) askAi(`/explica estos logs de Docker:\n\n\`\`\`\n${content}\n\`\`\``, true)
  }
  const aiBtn = btn('chat', 'Explicar errores con IA (⌘⇧E)', () => { void sendToAi() })

  pre.tabIndex = 0
  pre.addEventListener('keydown', e => {
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'e') { e.preventDefault(); void sendToAi() }
  })

  const head = document.createElement('div')
  head.className = 'docker-logs-head'
  head.append(Object.assign(document.createElement('span'), { textContent: i18nT('docker.logs') }), liveBtn, errBtn, refreshBtn, aiBtn)

  target.replaceChildren(head, pre)
  loadStatic()
  return {
    pause: () => {
      resumeLive = live
      stopLiveStream()
    },
    resume: () => {
      if (!resumeLive || disposed) return
      resumeLive = false
      void startLive()
    },
    dispose: () => {
      disposed = true
      resumeLive = false
      stopLiveStream()
    },
  }
}

// Interactive terminals deliberately stay alive while their panel is hidden.
export async function renderContainerTerminal(c: Container, target: HTMLElement, onBack?: () => void): Promise<DetailLifecycle> {
  const argv = await invoke<string[]>('docker_exec_argv', { container: c.name }).catch(() => null)
  if (!argv) {
    target.replaceChildren(Object.assign(document.createElement('div'), { className: 'docker-detail-hint', textContent: i18nT('docker.couldNotOpenTheTerminal') }))
    return { pause: noOp, resume: noOp, dispose: noOp }
  }
  const term = createTerminalPanel('', '', onBack, argv)
  const wrap = document.createElement('div')
  wrap.className = 'docker-term'
  wrap.appendChild(term.element)
  target.replaceChildren(wrap)
  requestAnimationFrame(() => term.fit())
  return { pause: noOp, resume: () => term.fit(), dispose: () => term.dispose() }
}
