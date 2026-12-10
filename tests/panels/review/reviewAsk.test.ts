import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
const handlers = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler)
    return () => handlers.delete(name)
  }),
}))

import { askReview } from '../../../src/panels/review/reviewAsk'

const emit = (kind: string, payload: unknown): void => handlers.get(`review://${kind}:q-1`)?.({ payload })

// The question goes to the daemon (`review.ask`), as from the phone and the
// CLI: it picks the session, falls over to another agent and files the answer
// under the review. The desktop only shows the answer as it comes.
describe('askReview', () => {
  beforeEach(() => { invoke.mockReset(); handlers.clear() })

  it('asks the daemon about that run and passes the answer on as it comes', async () => {
    const chunks: string[] = []
    invoke.mockImplementation(async (command: string) => {
      if (command !== 'review_ask') return
      emit('chunk', { text: 'It is ' })
      emit('chunk', { text: 'fine.' })
      emit('done', {})
    })

    const error = await askReview({ id: 'q-1', cwd: '/repo', branch: 'feat/x', runId: 'r-9', agent: 'codex', question: 'why?' }, text => chunks.push(text))

    expect(invoke).toHaveBeenCalledWith('review_ask', { id: 'q-1', cwd: '/repo', branch: 'feat/x', runId: 'r-9', agent: 'codex', question: 'why?' })
    expect(chunks.join('')).toBe('It is fine.')
    expect(error).toBeNull()
    expect(handlers.size).toBe(0)
  })

  it('says why when the daemon could not answer', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command !== 'review_ask') return
      emit('error', { message: 'no saved analysis for this branch' })
      emit('done', {})
    })

    expect(await askReview({ id: 'q-1', cwd: '/repo', branch: null, runId: null, agent: 'claude', question: 'why?' }, () => {})).toBe('no saved analysis for this branch')
  })

  it('says why when the request never reached the daemon', async () => {
    invoke.mockRejectedValue(new Error('daemon down'))

    expect(await askReview({ id: 'q-1', cwd: '/repo', branch: null, runId: null, agent: 'claude', question: 'why?' }, () => {})).toBe('daemon down')
    expect(handlers.size).toBe(0)
  })
})
