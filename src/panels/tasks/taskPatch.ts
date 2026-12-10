import { invoke } from '@tauri-apps/api/core'
import type { FilePatch } from '../../generated/bindings/FilePatch'

// Building the patch lives in Rust (`bento_review::diff`), next to whoever
// applies it: the hunks go exactly as they come out of the original `git diff`,
// which is why `git apply` is called with `--unidiff-zero`. Having half of it in
// each language was asking for them to drift apart.

/** The patch with the checked files in full and, for the rest, the chosen hunks. */
export function buildSelectedPatch(
  diff: string,
  wholeFiles: ReadonlySet<string>,
  selectedHunks: ReadonlyMap<string, ReadonlySet<number>>,
): Promise<string> {
  return invoke<string>('git_build_patch', {
    diff,
    wholeFiles: [...wholeFiles],
    selectedHunks: Object.fromEntries([...selectedHunks].map(([file, hunks]) => [file, [...hunks]])),
  })
}

/** A diff file split into header and hunks, for painting. */
export function parseFilePatch(chunk: string): Promise<FilePatch> {
  return invoke<FilePatch>('git_parse_file_patch', { chunk })
}
