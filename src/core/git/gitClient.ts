import { invoke } from '@tauri-apps/api/core'

// The branch questions Review and Tasks ask the backend.
export const gitClient = {
  // The repo's main branch, as the core works it out for every client
  // (`bento_review::branches::default_branch`); the name below only stands in
  // when the backend cannot be asked at all.
  defaultBranch: (repo: string): Promise<string> =>
    invoke<string>('git_default_branch', { repo }).catch(() => 'main'),
  reviewBranches: (repo: string): Promise<string[]> =>
    invoke<string[]>('git_review_branches', { repo }).catch(() => []),
  currentBranch: (path: string): Promise<string> =>
    invoke<string>('git_current_branch', { path }).catch(() => ''),
}
