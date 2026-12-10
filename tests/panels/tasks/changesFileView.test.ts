// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async (_cmd: string, _args?: unknown) => undefined as unknown),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { buildChangesFileView, RERENDER_DIFF_EVENT } from '../../../src/panels/tasks/ChangesFileView'

const flush = (): Promise<void> => new Promise(resolve => setTimeout(resolve, 0))

// A file as `git_changed_files_of` answers it (`bento_review::changes`).
const changed = (path: string, patch: string, added = 1, removed = 1, state = 'unstaged') => ({ path, state, added, removed, patch })

describe('changes file view', () => {
  it('renders patch content lazily and selects individual hunks', async () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    localStorage.setItem('bento.tasks.locale', 'en')
    const chunk = 'diff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-old\n+new\n'
    // Splitting the file into hunks belongs to `bento_review::diff`: whoever draws
    // and whoever builds the patch must count them the same way.
    mocks.invoke.mockResolvedValue({
      file: 'file.txt',
      header: 'diff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n',
      hunks: ['@@ -1 +1 @@\n-old\n+new\n'],
    })
    const checked = new Set<string>()
    const hunks = new Map<string, Set<number>>()
    const view = buildChangesFileView({ file: changed('file.txt', chunk), checkedFiles: checked, selectedHunks: hunks, renderPatch: raw => raw }) as HTMLDetailsElement
    expect(view.querySelector('.tasks-diff-code')).toBeNull()
    view.open = true
    view.dispatchEvent(new Event('toggle'))
    await flush()
    expect(mocks.invoke).toHaveBeenCalledWith('git_parse_file_patch', { chunk })
    expect(view.textContent).toContain('+new')
    const hunkCheck = view.querySelector('.tasks-hunk-check') as HTMLInputElement
    hunkCheck.checked = true
    hunkCheck.dispatchEvent(new Event('change'))
    expect(checked.has('file.txt')).toBe(true)
  })

  it('repaints an open file in the new layout and passes the file name', async () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    const chunk = 'diff --git a/a.ts b/a.ts\n@@ -1 +1 @@\n-old\n+new\n'
    mocks.invoke.mockResolvedValue({ file: 'a.ts', header: 'diff --git a/a.ts b/a.ts\n', hunks: ['@@ -1 +1 @@\n-old\n+new\n'] })
    let layout = 'unified'
    const renderPatch = (raw: string, file: string): string => `${layout}:${file}:${raw.length}`
    const view = buildChangesFileView({ file: changed('a.ts', chunk), checkedFiles: new Set(), selectedHunks: new Map(), renderPatch }) as HTMLDetailsElement
    view.open = true
    view.dispatchEvent(new Event('toggle'))
    await flush()
    expect(view.textContent).toContain('unified:a.ts:')
    layout = 'split'
    view.dispatchEvent(new Event(RERENDER_DIFF_EVENT))
    await flush()
    expect(view.textContent).toContain('split:a.ts:')
    expect(view.textContent).not.toContain('unified:')
  })

  // The counts and the state are the shared rule's, not recounted here: a
  // removed `-- comment` reads `--- comment` and the old count missed it.
  it('shows the state and counts the file comes with', () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    const patch = 'diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1 +1 @@\n--- note\n+select 1\n'
    const view = buildChangesFileView({ file: changed('q.sql', patch, 1, 1, 'staged'), checkedFiles: new Set(), selectedHunks: new Map(), renderPatch: raw => raw })
    expect(view.querySelector('.tasks-diff-name')?.textContent).toBe('q.sql')
    expect(view.querySelector('.tasks-diff-add')?.textContent).toBe('+1')
    expect(view.querySelector('.tasks-diff-del')?.textContent).toBe('-1')
    expect(view.querySelector('.tasks-file-state--staged')?.textContent).toBe('staged')
  })
})
