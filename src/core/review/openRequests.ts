import { createPanelRequests } from '../workspace/panelRequests'

// A task handed to Tech Review: its project and branch, reviewed in the
// task's own worktree (`core/workspace/panelRequests`).
export const OPEN_REVIEW_EVENT = 'bento:open-review'

export interface ReviewRequest {
  project: string
  branch: string
}

const requests = createPanelRequests<ReviewRequest>(OPEN_REVIEW_EVENT)

export const requestReview = requests.request
export const onReviewRequest = requests.on
