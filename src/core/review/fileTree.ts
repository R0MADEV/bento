import { invoke } from '@tauri-apps/api/core'
import type { TreeEntry } from '../../generated/bindings/TreeEntry'

export type { TreeEntry }

// A review's files grouped by folder: folder headings in name order, files by
// their index in `paths`. Built in Rust (`bento_review::file_tree`), the tree
// the CLI and the phone draw too.
export function reviewFileTree(paths: string[]): Promise<TreeEntry[]> {
  return invoke<TreeEntry[]>('review_file_tree', { paths })
}
