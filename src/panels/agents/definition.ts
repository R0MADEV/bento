import type { PanelDefinition } from '../registry'
import { appT } from '../../core/i18n'
import { lazyPanel } from '../lazyPanel'

export function agentsPanelDefinition(): PanelDefinition {
  return {
    type: 'terminal',
    title: appT('panelTerminal'),
    // Through `lazyPanel`: closed before its code loads, the hub is disposed
    // as soon as it is made instead of living on, terminals and poll included.
    create: (ctx) => {
      const panel = lazyPanel(async () => {
        const { createAgentsPanel } = await import('./AgentsPanel')
        return createAgentsPanel(ctx.projectPath ?? '')
      })
      panel.element.classList.add('agents-hub-wrapper')
      return panel
    },
  }
}
