import { appT } from '../../core/i18n'
import { t as i18nT } from '../../i18n'

// The agents hub's own list. In a task's dock it sits inside a sidebar
// already titled "Terminal", and a second "Terminal" read as the terminal
// shown twice: there it names what it lists, the agents.
export function hubSidebarTitle(inTaskDock: boolean): string {
  if (inTaskDock) return i18nT('agents.title')
  return appT('panelTerminal')
}
