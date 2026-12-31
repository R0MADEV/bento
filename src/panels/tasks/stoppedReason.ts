import { invoke } from '@tauri-apps/api/core'
import type { Container } from '../../core/docker/containers'
import type { Stopped } from '../../generated/bindings/Stopped'
import { taskT } from './i18n'

// Why a stopped container stopped, under its row: the core picks the code and
// the log lines that tell why (`bento_docker::stopped`); this only paints.
// Read once per stop (its status names the moment), not on every refresh.

const EXITED = 'exited'
const read = new Map<string, Promise<Stopped | null>>()

function reasonOf(container: Container): Promise<Stopped | null> {
  const key = `${container.name}|${container.status}`
  let found = read.get(key)
  if (!found) {
    found = invoke<Stopped>('docker_stopped_reason', { id: container.name, status: container.status }).catch(() => null)
    read.set(key, found)
  }
  return found
}

export function stoppedReason(container: Container): HTMLElement | null {
  if (container.state !== EXITED) return null
  const element = document.createElement('div')
  element.className = 'tasks-ctr-why'
  void reasonOf(container).then(stopped => {
    if (!stopped || !stopped.lines.length) { element.remove(); return }
    const title = stopped.exitCode === null ? taskT('stoppedWhy') : taskT('stoppedWhyCode', { code: stopped.exitCode })
    const head = Object.assign(document.createElement('div'), { className: 'tasks-ctr-why-head', textContent: title })
    const lines = Object.assign(document.createElement('pre'), { className: 'tasks-ctr-why-lines', textContent: stopped.lines.join('\n') })
    element.replaceChildren(head, lines)
  })
  return element
}
