import { createPanelRequests } from '../workspace/panelRequests'
import type { TabRequest } from './webTabs'

// Any panel (a task's stack, a link) can ask to open a page in Bento's web
// panel (`core/workspace/panelRequests`).
export const OPEN_WEB_EVENT = 'bento:open-web'

const requests = createPanelRequests<TabRequest>(OPEN_WEB_EVENT)

export const requestWebTab = requests.request
export const onWebTabRequest = requests.on
