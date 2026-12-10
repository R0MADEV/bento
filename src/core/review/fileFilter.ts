import { invoke } from '@tauri-apps/api/core'
import type { FileFilter } from '../../generated/bindings/FileFilter'
import type { FilteredFiles } from '../../generated/bindings/FilteredFiles'
import type { FilterFile } from '../../generated/bindings/FilterFile'

export type { FileFilter, FilteredFiles, FilterFile }

// Which of a review's files `filter` and `search` show (by index), every
// filter's count over what the search finds, and the filter that acted
// ("commented" is "all" once no file has comments). Decided in Rust
// (`bento_review::file_filter`), as the CLI and the phone do.
export function filterReviewFiles(files: FilterFile[], filter: FileFilter, search: string): Promise<FilteredFiles> {
  return invoke<FilteredFiles>('review_file_filter', { files, filter, search })
}
