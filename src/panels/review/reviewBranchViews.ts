import { buildReviewPage, type ReviewPage } from './reviewOpenPage'
import { buildReviewEnvironment, type ReviewEnvironment } from './reviewEnvironment'
import { selectedBranchWorktree, type SelectedBranch } from './reviewBranchWorktree'

// What the branch under review opens beside its diff: its page (🌐) and its
// environment, each in the branch's worktree, made as a review's when it has
// none. One shown at a time.

export interface BranchViewsDeps {
  selection: SelectedBranch
  detail: HTMLElement
  openPageBtn: HTMLButtonElement
  prepareEnvBtn: HTMLButtonElement
  // A worktree was made or found for the branch: the list shows it.
  onWorktree: () => void
}

export interface BranchViews { page: ReviewPage, environment: ReviewEnvironment }

export function wireBranchViews(deps: BranchViewsDeps): BranchViews {
  const page = buildReviewPage({ ...deps.selection, detail: deps.detail, onWorktree: deps.onWorktree })
  const environment = buildReviewEnvironment(deps.detail)
  deps.openPageBtn.addEventListener('click', () => { environment.close(); void page.open() })
  // The branch's environment without launching a review: its stack shown to start.
  deps.prepareEnvBtn.addEventListener('click', () => {
    void selectedBranchWorktree(deps.selection).then(worktree => {
      if (!worktree) return
      deps.onWorktree()
      page.close()
      void environment.open(worktree, worktree.branch ?? '')
    })
  })
  return { page, environment }
}
