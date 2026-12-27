// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  calls: [] as string[],
  onLine: null as ((event: { payload: unknown }) => void) | null,
}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) => {
    mocks.calls.push(cmd)
    if (cmd === 'docker_logs') return 'old'
    return undefined
  }),
}))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, handler: (event: { payload: unknown }) => void) => {
    mocks.calls.push('listen')
    mocks.onLine = handler
    return () => { mocks.onLine = null }
  }),
}))
vi.mock('../../../src/ui/askAi', () => ({ askAi: vi.fn() }))
vi.mock('../../../src/panels/terminal/TerminalPanel', () => ({ createTerminalPanel: vi.fn() }))

import { renderContainerLogs } from '../../../src/panels/docker/containerDetail'
import type { Container } from '../../../src/core/docker/containers'

const web: Container = { id: '1', name: 'web', image: 'i', state: 'running', status: '', ports: '', project: '' }
const flush = (): Promise<void> => new Promise(resolve => setTimeout(resolve, 0))

let target: HTMLElement
const button = (index: number): HTMLButtonElement => target.querySelectorAll<HTMLButtonElement>('.docker-logs-head button')[index]
const shown = (): string => target.querySelector('.docker-logs')!.textContent ?? ''

// Each line comes from the core with whether it is an error's, its trace
// included (`bento_docker::log_follow`).
const write = (text: string, isError = false): void => mocks.onLine?.({ payload: [{ text, isError }] })

describe('a container log followed live', () => {
  beforeEach(async () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    mocks.calls.length = 0
    target = document.createElement('div')
    renderContainerLogs(web, target)
    await flush()
    button(0).click()
    await flush()
  })

  it('listens before it starts, so the first lines are not lost', () => {
    expect(mocks.calls.indexOf('listen')).toBeLessThan(mocks.calls.indexOf('docker_logs_follow'))
  })

  it('adds each line as it comes', () => {
    write('GET / 200')
    write('ready')
    expect(shown()).toBe('GET / 200\nready\n')
  })

  it('keeps the trace under an error when only the errors are shown', () => {
    write('GET / 200')
    button(1).click()
    expect(shown()).toBe('')
    write('[ERROR] boom', true)
    write('    at main.rs:3', true)
    write('ready')
    expect(shown()).toBe('[ERROR] boom\n    at main.rs:3\n')
    button(1).click()
    expect(shown()).toBe('GET / 200\n[ERROR] boom\n    at main.rs:3\nready\n')
  })
})
