import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { parseConflictHunks, reconstructFromHunks, type ConflictSegment } from '../../../src/core/git/conflictWorkflow'

// The hunks and the rebuilt file are the core's (`bento_review::conflicts`),
// which knows diff3's base section too.
describe('conflict workflow', () => {
  beforeEach(() => { invoke.mockReset() })

  it('asks the core for the hunks of a file in conflict', async () => {
    const hunks: ConflictSegment[] = [{ type: 'hunk', ours: ['a'], theirs: ['b'], label: 'HEAD', choice: null }]
    invoke.mockResolvedValue(hunks)
    expect(await parseConflictHunks('<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x')).toEqual(hunks)
    expect(invoke).toHaveBeenCalledWith('conflict_hunks', { content: '<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x' })
  })

  it('asks the core to put the file back together from the choices', async () => {
    const segments: ConflictSegment[] = [{ type: 'hunk', ours: ['a'], theirs: ['b'], label: 'HEAD', choice: 'both' }]
    invoke.mockResolvedValue('a\nb')
    expect(await reconstructFromHunks(segments)).toBe('a\nb')
    expect(invoke).toHaveBeenCalledWith('conflict_rebuild', { segments })
  })
})
