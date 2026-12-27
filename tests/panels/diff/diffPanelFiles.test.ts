// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { createDiffPanel } from '../../../src/panels/diff/DiffPanel'

// The worktree's diff came to the webview whole and went back to Rust to be
// cut into files: twice over IPC for what can be hundreds of kilobytes.
describe('the Diff panel on a worktree', () => {
  it('lists the files the core cut, without sending the diff back', async () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    localStorage.setItem('bento.locale', 'en')
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'git_diff_files') return { hash: 'h1', files: [{ file: 'src/a.ts', chunk: 'diff --git a/src/a.ts b/src/a.ts\n', additions: 1, deletions: 1, state: 'M' }] }
      return null
    })
    // A panel opened with no session reopens the repo it last showed.
    localStorage.setItem('bento.diff.repo', '/repo')
    const { element } = createDiffPanel('')
    await vi.waitFor(() => expect(element.textContent).toContain('src/a.ts'))
    expect(invokeMock).toHaveBeenCalledWith('git_diff_files', { path: '/repo' })
    expect(invokeMock).not.toHaveBeenCalledWith('git_patch_files', expect.anything())
  })
})
