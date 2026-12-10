import { invoke } from '@tauri-apps/api/core'
import type { ConflictSegment } from '../../generated/bindings/ConflictSegment'
import type { ConflictChoice } from '../../generated/bindings/ConflictChoice'

export type { ConflictSegment, ConflictChoice }

// A file in conflict, hunk by hunk, and put back together from the side
// chosen for each: the core's (`bento_review::conflicts`), diff3 included.
export function parseConflictHunks(content: string): Promise<ConflictSegment[]> {
  return invoke<ConflictSegment[]>('conflict_hunks', { content })
}

export function reconstructFromHunks(segments: ConflictSegment[]): Promise<string> {
  return invoke<string>('conflict_rebuild', { segments })
}
