import type { PanelDefinition } from '../registry'
import { lazyPanel } from '../lazyPanel'
import { appT } from '../../core/i18n'

export const rulesPanelDefinition: PanelDefinition = {
  type: 'rules',
  title: appT('panelRules'),
  create: ctx => lazyPanel(async () => {
    const { createRulesPanel } = await import('./RulesPanel')
    return createRulesPanel(ctx.projectPath)
  }, { deferWhileHidden: true }),
}
