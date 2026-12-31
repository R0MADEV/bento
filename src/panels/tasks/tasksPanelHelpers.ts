import { rowAction as iconBtn } from '../../ui/helpers/iconButton'
import { taskT } from './i18n'
import type { TasksPanelCtx } from './tasksPanelContext'

export function note(text: string, cls = 'tasks-note'): HTMLElement {
  return Object.assign(document.createElement('div'), { className: cls, textContent: text })
}

export { rowAction as iconBtn, toolButton as iconButton } from '../../ui/helpers/iconButton'

export function buildSubHead(title: string, goBack: () => void, ...extra: HTMLElement[]): HTMLElement {
  const head = document.createElement('div')
  head.className = 'tasks-sub-head'
  head.append(
    iconBtn('arrow-left', taskT('back'), goBack),
    Object.assign(document.createElement('span'), { className: 'tasks-sub-title', textContent: title }),
    ...extra,
  )
  return head
}

export function showDetail(ctx: TasksPanelCtx, ...nodes: HTMLElement[]): void {
  ctx.detailPane.replaceChildren(...nodes)
}
