// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(async () => ({ app: 510 * 1024 * 1024, terminals: 560 * 1024 * 1024 })),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { createAgentStatusBar } from '../../src/ui/agentStatusBar'

const settle = async (): Promise<void> => {
  for (let index = 0; index < 6; index += 1) await Promise.resolve()
}

describe('agent status bar memory polling lifecycle', () => {
  beforeEach(() => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true)
  })

  afterEach(() => {
    vi.restoreAllMocks()
    vi.useRealTimers()
    invokeMock.mockClear()
    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
  })

  it("shows Bento's own memory apart from what runs in its terminals", async () => {
    const bar = createAgentStatusBar({ onOpenAgents: () => {} })
    await settle()

    const values = [...bar.element.querySelectorAll('.app-memory-value')].map(value => value.textContent)
    expect(values).toEqual(['510 MB', '560 MB'])
    bar.dispose()
  })

  it('keeps one scheduled refresh across visibility changes and cancels it on dispose', async () => {
    vi.useFakeTimers()
    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
    const bar = createAgentStatusBar({ onOpenAgents: () => {} })
    await settle()
    expect(vi.getTimerCount()).toBe(1)

    Object.defineProperty(document, 'hidden', { configurable: true, value: true })
    document.dispatchEvent(new Event('visibilitychange'))
    expect(vi.getTimerCount()).toBe(0)

    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
    document.dispatchEvent(new Event('visibilitychange'))
    await settle()
    expect(vi.getTimerCount()).toBe(1)

    document.dispatchEvent(new Event('visibilitychange'))
    await settle()
    expect(vi.getTimerCount()).toBe(1)

    bar.dispose()
    expect(vi.getTimerCount()).toBe(0)
  })

  // Nobody reads the bar while working in another app: reading it every few
  // seconds then only kept Bento awake.
  it('stops reading while the window is not focused, and reads again on focus', async () => {
    vi.useFakeTimers()
    const bar = createAgentStatusBar({ onOpenAgents: () => {} })
    await settle()
    expect(vi.getTimerCount()).toBe(1)

    vi.spyOn(document, 'hasFocus').mockReturnValue(false)
    window.dispatchEvent(new Event('blur'))
    expect(vi.getTimerCount()).toBe(0)

    invokeMock.mockClear()
    vi.spyOn(document, 'hasFocus').mockReturnValue(true)
    window.dispatchEvent(new Event('focus'))
    await settle()
    expect(invokeMock).toHaveBeenCalledTimes(1)
    expect(vi.getTimerCount()).toBe(1)

    bar.dispose()
    expect(vi.getTimerCount()).toBe(0)
  })
})
