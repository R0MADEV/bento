// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))
vi.mock('@tauri-apps/plugin-shell', () => ({ open: vi.fn() }))

import { taskUrlList } from '../../../src/panels/tasks/taskUrlList'
import { ownNamesNote } from '../../../src/panels/tasks/taskPageChecks'

const worktree = { path: '/r/konect.worktrees/feat-x', branch: 'feat/x' }

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) await Promise.resolve()
}

// konect's devcontainer: `app` ran, its dev server did not; nobody knew why
// the page stayed empty.
describe('the pages of a worktree', () => {
  it('say why one will not open, under it', async () => {
    invokeMock.mockImplementation(async (command: string) => command === 'worktree_page_states'
      ? [
          { kind: 'notListening', service: 'app', port: 3000 },
          { kind: 'serving' },
          { kind: 'stopped', service: 'litellm' },
        ]
      : [])
    const list = taskUrlList([
      { service: 'port 3000', url: 'http://localhost:20110' },
      { service: 'port 8080', url: 'http://localhost:20105' },
      { service: 'port 4000', url: 'http://localhost:20112' },
    ], worktree)
    await settle()
    const notes = [...list.querySelectorAll('.tasks-url-why')].map(note => note.textContent ?? '')
    expect(notes).toHaveLength(2)
    expect(notes[0]).toContain('app')
    expect(notes[0]).toContain('3000')
    expect(notes[1]).toContain('litellm')
  })

  it('name main\'s addresses the worktree answers on its own, only when there are some', async () => {
    invokeMock.mockResolvedValueOnce([{ host: 'auth-nixon.localhost', path: '', own: 'http://localhost:20105' }])
    const note = ownNamesNote(worktree)
    await settle()
    expect(note.textContent).toContain('auth-nixon.localhost')
    expect(note.textContent).toContain('http://localhost:20105')
    expect(note.hidden).toBe(false)

    invokeMock.mockResolvedValueOnce([])
    const none = ownNamesNote(worktree)
    await settle()
    expect(none.hidden).toBe(true)
  })
})
