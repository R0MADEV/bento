import { folderName } from '../folderName'
import type { ServiceUrl } from '../../generated/bindings/ServiceUrl'
import type { TabRequest } from './webTabs'

// A page of a worktree's stack opens in Bento in that worktree's own session
// (its cookies and logins apart from the other branches), in a tab named
// after its branch — and after the service when the stack serves several.

export interface WorktreeRef {
  path: string
  branch: string | null
}

// A page of a worktree's stack, as the core lists it.
export type StackPage = ServiceUrl

const HEADS = 'refs/heads/'

function worktreeName(worktree: WorktreeRef): string {
  const branch = worktree.branch ?? ''
  if (branch) return branch.startsWith(HEADS) ? branch.slice(HEADS.length) : branch
  return folderName(worktree.path)
}

export function worktreeTabRequest(worktree: WorktreeRef, page: StackPage, pagesInStack: number): TabRequest {
  const name = worktreeName(worktree)
  const title = pagesInStack > 1 ? `${name} · ${page.service}` : name
  return { url: page.url, title, session: worktree.path }
}

// A worktree whose stack Bento does not run (a dev server started by hand):
// its tab and session are ready, the user types the address.
export function worktreeBlankTab(worktree: WorktreeRef): TabRequest {
  return { url: '', title: worktreeName(worktree), session: worktree.path }
}

// Every page of a worktree's stack, each in its tab; only the first loads now,
// the others wait in the background until shown. With none, the blank tab.
export function worktreePagesRequests(worktree: WorktreeRef, pages: StackPage[]): TabRequest[] {
  if (!pages.length) return [worktreeBlankTab(worktree)]
  const requests: TabRequest[] = []
  for (const page of pages) {
    const request = worktreeTabRequest(worktree, page, pages.length)
    if (requests.length) request.background = true
    requests.push(request)
  }
  return requests
}
