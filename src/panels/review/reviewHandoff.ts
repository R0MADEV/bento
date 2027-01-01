import { icon } from '../../ui/helpers/icons'
import { requestTask } from '../../core/tasks/openRequests'
import { reviewT } from './i18n'

// A review that does not pass: its branch goes back to its task in Tasks,
// to go on in the same worktree. Nothing is moved or deleted; the task was
// never taken out of Tasks.

export interface BackToTasksDeps {
  getRepoPath: () => string
  getSelectedBranch: () => string | null
  tell: (text: string) => void
}

export function buildBackToTasks(deps: BackToTasksDeps): HTMLButtonElement {
  const button = Object.assign(document.createElement('button'), { className: 'review-icon-btn', type: 'button', title: reviewT('backToTasks') })
  button.innerHTML = icon('arrow-left')
  button.addEventListener('click', () => {
    const branch = deps.getSelectedBranch()
    if (!branch) { deps.tell(reviewT('selectBranchFirst')); return }
    requestTask({ project: deps.getRepoPath(), branch })
  })
  return button
}
