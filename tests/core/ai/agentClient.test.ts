import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
  invoke: vi.fn(async () => undefined),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (event: string, handler: (event: { payload: unknown }) => void) => {
    mocks.listeners.set(event, handler)
    return () => mocks.listeners.delete(event)
  }),
}))

import { buildContext, truncateHistory, type AgentParams } from '../../../src/core/ai/agentClient'

const params = (overrides: Partial<AgentParams> = {}): AgentParams => ({
  agent: 'claude', message: 'hello', history: [], projectPath: '/tmp/project', ...overrides,
})

describe('Agent client context', () => {
  beforeEach(() => { mocks.listeners.clear(); mocks.invoke.mockClear() })
  it('keeps the newest history within its budget', () => {
    const history = truncateHistory([
      { role: 'user', content: 'old'.repeat(10_000) },
      { role: 'user', content: 'new' },
    ], 10)
    expect(history).toEqual([{ role: 'user', content: 'new' }])
  })

  it('truncates combined context instead of exceeding the budget', () => {
    const result = buildContext(params({ message: 'm'.repeat(30_000), diff: 'd'.repeat(30_000) }))
    expect(result.message.length).toBeLessThanOrEqual(28_000)
    expect(result.message).toContain('[context truncated]')
  })
})
