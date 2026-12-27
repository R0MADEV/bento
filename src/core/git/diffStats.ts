import { invoke } from '@tauri-apps/api/core'
import type { PatchFile } from '../../generated/bindings/PatchFile'

export type { PatchFile }

/** A diff already cut by the core (`git_*_diff_files`), with a hash that
 * changes when the diff does: a refresh compares that, not the text. */
export interface DiffFiles {
  hash: string
  files: PatchFile[]
}

// A patch cut into its files, each with its chunk, counts and state (A/D/M),
// cut and counted in Rust (`bento_review::changes::patch_files`), as the CLI
// and the phone list them. A removed `-- comment` line counts as removed.
export async function loadPatchFiles(raw: string): Promise<PatchFile[]> {
  if (!raw.trim()) return []
  const files = await invoke<PatchFile[]>('git_patch_files', { patch: raw })
  return Array.isArray(files) ? files : []
}
