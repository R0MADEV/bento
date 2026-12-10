import { invoke } from '@tauri-apps/api/core'
import type { SplitRow } from '../../generated/bindings/SplitRow'
import type { DiffLine } from '../../generated/bindings/DiffLine'

export type { SplitRow, DiffLine }

// A patch as numbered lines (one column), or in two columns (old | new) with
// each side's real line numbers. The
// rows are counted in Rust (`bento_review::diff_lines`), the same code the CLI
// and the phone page draw from: a line number is what a review comment is
// anchored to, so every client has to count it the same way.
export function loadDiffLines(patch: string): Promise<DiffLine[]> {
  return invoke<DiffLine[]>('git_diff_lines', { patch })
}

export function loadSplitRows(patch: string): Promise<SplitRow[]> {
  return invoke<SplitRow[]>('git_diff_split_rows', { patch })
}
