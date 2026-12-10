import { describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async () => null as unknown) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { deleteReviewCheckpoint, listReviewCheckpoints, loadReviewCheckpoint } from '../../../src/panels/review/reviewCheckpoints'

describe('loadReviewCheckpoint', () => {
  it('prefers the shared store over the browser copy', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => (cmd === 'review_checkpoint_get'
      ? { content: 'del disco', commit: 'abc1234', branch: 'feat/a', session_id: 's1', session_agent: 'codex', run_id: 'r-4' }
      : null))
    await expect(loadReviewCheckpoint('/repo', 'feat/a', JSON.stringify({ content: 'del navegador', commit: 'x', branch: 'feat/a' })))
      .resolves.toMatchObject({ content: 'del disco', commit: 'abc1234', sessionId: 's1', sessionAgent: 'codex', runId: 'r-4' })
  })

  it('falls back to the browser copy for reviews saved before the move', async () => {
    mocks.invoke.mockImplementation(async () => null)
    await expect(loadReviewCheckpoint('/repo', 'feat/a', JSON.stringify({ content: 'del navegador', commit: 'x', branch: 'feat/a' })))
      .resolves.toMatchObject({ content: 'del navegador' })
  })

  it('returns null when neither has it', async () => {
    mocks.invoke.mockImplementation(async () => null)
    await expect(loadReviewCheckpoint('/repo', 'feat/a', null)).resolves.toBeNull()
  })
})

describe('the saved history', () => {
  it("lists the project's reviews, not the branch's", async () => {
    // A review run from the TUI is archived under the base and one from the
    // desktop under the branch: by project both come out.
    const metas = [{ base: 'main', saved_at: '2026-08-27T09:00:00Z', resumable: true }]
    mocks.invoke.mockImplementation(async (cmd: string) => (cmd === 'review_checkpoints_list' ? metas : null))

    await expect(listReviewCheckpoints('/repo')).resolves.toEqual(metas)
  })

  it('returns an empty list if the command fails, instead of breaking the panel', async () => {
    mocks.invoke.mockImplementation(async () => { throw new Error('sin daemon') })

    await expect(listReviewCheckpoints('/repo')).resolves.toEqual([])
  })

  it("opens the run you ask for, not the branch's newest", async () => {
    const calls: unknown[] = []
    mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
      calls.push(args)
      return cmd === 'review_checkpoint_get' ? { content: 'ese run', commit: 'abc1234', branch: 'feat/a' } : null
    })

    await expect(loadReviewCheckpoint('/repo', 'feat/a', null, 'run-2'))
      .resolves.toMatchObject({ content: 'ese run' })
    expect(calls[0]).toMatchObject({ cwd: '/repo', base: 'feat/a', runId: 'run-2' })
  })

  it('deletes by naming the run, which is what reaches the file', async () => {
    const calls: unknown[] = []
    mocks.invoke.mockImplementation(async (_cmd: string, args?: unknown) => { calls.push(args); return null })

    await deleteReviewCheckpoint('/repo', 'main', 'run-2')

    expect(calls[0]).toMatchObject({ cwd: '/repo', base: 'main', runId: 'run-2' })
  })
})
