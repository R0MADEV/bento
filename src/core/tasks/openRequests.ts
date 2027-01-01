import { createPanelRequests } from '../workspace/panelRequests'

// A branch sent back from Tech Review to its task, to go on working in the
// same worktree (`core/workspace/panelRequests`).
export const OPEN_TASK_EVENT = 'bento:open-task'

export interface TaskRequest {
  project: string
  branch: string
}

const requests = createPanelRequests<TaskRequest>(OPEN_TASK_EVENT)

export const requestTask = requests.request
export const onTaskRequest = requests.on
