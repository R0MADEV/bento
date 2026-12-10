import { t as i18nT } from '../../i18n'
import type { AgentAttention } from '../../core/terminal/agentDockState'

const STATUS_ICON: Record<string, string> = {
  working: '●',
  blocked: '◉',
  idle: '○',
}

// One agent's row in the hub's sidebar: its status, name, where it runs, and
// whether it wants the user's eyes.
export interface AgentRow {
  name: string
  status: string
  title: string
  location: string
  isActive: boolean
  exited: boolean
  attention?: AgentAttention
  onRename: (nameEl: HTMLElement) => void
  onClose: () => void
  onActivate: () => void
}

export function agentSidebarRow(row: AgentRow): HTMLLIElement {
  const li = document.createElement('li')
  li.className = `agents-sidebar-item${row.isActive ? ' active' : ''}${row.exited ? ' exited' : ''}`
  li.dataset.status = row.status
  if (row.attention) li.dataset.attention = row.attention

  const icon = document.createElement('span')
  icon.className = 'agents-sidebar-icon'
  // Exited agents show a hollow marker; live ones use their status icon.
  icon.textContent = row.exited ? '✕' : (STATUS_ICON[row.status] ?? '○')

  const info = document.createElement('div')
  info.className = 'agents-sidebar-info'

  const nameRow = document.createElement('div')
  nameRow.className = 'agents-sidebar-name-row'

  const nameEl = document.createElement('span')
  nameEl.className = 'agents-sidebar-name'
  nameEl.textContent = row.name
  nameEl.addEventListener('dblclick', e => {
    e.stopPropagation()
    row.onRename(nameEl)
  })

  // Tooltip on the whole row: name + path (useful when name is truncated)
  li.title = row.title ? `${row.name}\n${row.title}` : row.name

  const closeBtn = document.createElement('button')
  closeBtn.className = 'agents-sidebar-close'
  closeBtn.textContent = '×'
  closeBtn.title = i18nT('agents.closeAgent')
  closeBtn.addEventListener('click', e => {
    e.stopPropagation()
    row.onClose()
  })

  nameRow.append(nameEl, ...attentionBadge(row.attention), closeBtn)

  const cwd = document.createElement('div')
  cwd.className = 'agents-sidebar-cwd'
  cwd.textContent = row.location
  cwd.title = row.location

  info.append(nameRow, cwd)
  li.append(icon, info)
  li.addEventListener('click', row.onActivate)
  return li
}

function attentionBadge(attention?: AgentAttention): HTMLElement[] {
  if (!attention) return []
  const badge = document.createElement('span')
  badge.className = 'agents-sidebar-badge'
  badge.dataset.kind = attention
  const label = attention === 'blocked' ? i18nT('agents.waitingForInput') : i18nT('agents.wantsAttention')
  badge.title = label
  badge.setAttribute('aria-label', label)
  return [badge]
}
