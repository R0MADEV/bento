import { describe, expect, it, vi } from 'vitest'

const handlers = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>())
const invoke = vi.hoisted(() => vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler)
    return () => handlers.delete(name)
  }),
}))

import { ReviewRunCollector, followReviewOnEngine } from '../../../src/panels/review/reviewEngineRun'

// The drawer renders runs; the engine reports events. Getting the boundaries
// wrong here means one agent's findings appear under another's name.

describe('ReviewRunCollector', () => {
  it('keeps each agent report under the stage it belongs to', () => {
    const collector = new ReviewRunCollector()

    collector.startStage('Agente 1/2 (claude)', 'claude')
    collector.append('hallazgo de claude')
    collector.startStage('Agente 2/2 (codex)', 'codex')
    collector.append('hallazgo de codex')
    collector.close()

    expect(collector.runs).toHaveLength(2)
    expect(collector.runs[0]).toMatchObject({ label: 'Agente 1/2 (claude)', report: 'hallazgo de claude' })
    expect(collector.runs[1]).toMatchObject({ label: 'Agente 2/2 (codex)', report: 'hallazgo de codex' })
  })

  it('labels the verification the way the panel always did', () => {
    const collector = new ReviewRunCollector()
    collector.startSynthesis('opencode')
    collector.append('informe final')
    collector.close()

    expect(collector.runs[0]).toMatchObject({ label: 'Síntesis final', agent: 'opencode' })
  })

  it('drops a stage that produced neither report nor error', () => {
    // An empty run would render as a heading with nothing under it.
    const collector = new ReviewRunCollector()
    collector.startStage('Agente 1/2 (claude)', 'claude')
    collector.close()

    expect(collector.runs).toHaveLength(0)
  })

  it('keeps a failed stage so the drawer can say what went wrong', () => {
    const collector = new ReviewRunCollector()
    collector.startStage('Agente 1/2 (claude)', 'claude')
    collector.fail('claude no encontrado', 'claude')
    collector.close()

    expect(collector.runs[0]).toMatchObject({ error: 'claude no encontrado' })
  })

  it('attributes an error with no stage open rather than losing it', () => {
    // The engine rejects an invalid base before any stage starts; that message
    // is the only thing the user gets.
    const collector = new ReviewRunCollector()
    collector.fail('rama base inválida', 'claude')
    collector.close()

    expect(collector.runs).toHaveLength(1)
    expect(collector.runs[0].error).toBe('rama base inválida')
  })

  it('attaches the session to the run in flight', () => {
    const collector = new ReviewRunCollector()
    collector.startSynthesis('codex')
    collector.append('final')
    collector.setSession('sess-9')
    collector.close()

    expect(collector.runs[0].sessionId).toBe('sess-9')
  })

  it('joins the chunks of one stage into a single report', () => {
    const collector = new ReviewRunCollector()
    collector.startStage('Agente 1/1 (claude)', 'claude')
    collector.append('primera parte ')
    collector.append('y segunda')
    collector.close()

    expect(collector.runs[0].report).toBe('primera parte y segunda')
  })

  it('closing twice does not duplicate the run', () => {
    const collector = new ReviewRunCollector()
    collector.startStage('Agente 1/1 (claude)', 'claude')
    collector.append('algo')
    collector.close()
    collector.close()

    expect(collector.runs).toHaveLength(1)
  })
})

describe('followReviewOnEngine', () => {
  it('names each stage by the agent the engine says ran it, not by its position', async () => {
    // A plan is not one stage per agent (a large diff is sliced), so the n-th
    // stage is not the n-th agent picked.
    const emit = (kind: string, payload: unknown): void => handlers.get(`review://${kind}:r-1`)?.({ payload })
    const onRun = vi.fn()
    const { done } = followReviewOnEngine(
      { runId: 'r-1', agents: ['claude', 'codex'] },
      { onRun, onStatus: vi.fn(), onTool: vi.fn(), onChunk: vi.fn() },
    )
    await vi.waitFor(() => expect(handlers.has('review://done:r-1')).toBe(true))

    emit('batch', { index: 1, total: 2, agent: 'codex', label: 'Agente 2/2 (codex)' })
    emit('chunk', { text: 'codex report' })
    emit('batch', { index: 2, total: 2, agent: 'claude', label: 'Agente 1/2 (claude)' })
    emit('chunk', { text: 'claude report' })
    emit('done', {})

    const runs = await done
    expect(runs.map(run => [run.label, run.agent])).toEqual([
      ['Agente 2/2 (codex)', 'codex'],
      ['Agente 1/2 (claude)', 'claude'],
    ])
  })

  it('follows the review the daemon runs, by its id', async () => {
    invoke.mockClear()
    followReviewOnEngine({ runId: 'r-2', agents: ['claude'] }, { onRun: vi.fn(), onStatus: vi.fn(), onTool: vi.fn(), onChunk: vi.fn() })
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('review_follow', { id: 'r-2' }))
  })

  it('leaving stops only the following; stopping reaches the review itself', async () => {
    invoke.mockClear()
    const run = followReviewOnEngine({ runId: 'r-3', agents: ['claude'] }, { onRun: vi.fn(), onStatus: vi.fn(), onTool: vi.fn(), onChunk: vi.fn() })
    run.leave()
    expect(invoke).toHaveBeenCalledWith('review_unfollow', { id: 'r-3' })
    expect(invoke).not.toHaveBeenCalledWith('review_cancel', expect.anything())
    run.cancel()
    expect(invoke).toHaveBeenCalledWith('review_cancel', { id: 'r-3' })
  })
})
