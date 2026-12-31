import { invoke } from '@tauri-apps/api/core'
import type { WorktreeRef } from '../../core/web/worktreeTab'
import type { OwnName } from '../../generated/bindings/OwnName'
import type { ServiceUrl } from '../../generated/bindings/ServiceUrl'
import type { PageState } from '../../generated/bindings/PageState'
import { taskT } from './i18n'

// Why a page of a worktree will not open, and which of main's addresses the
// worktree answers on its own: the core decides both
// (`bento_docker::page_state`, `bento_docker::own_names`); this only paints.

function textOf(state: PageState): string | null {
  switch (state.kind) {
    case 'notListening': return taskT('pageNotListening', { service: state.service, port: state.port })
    case 'stopped': return taskT('pageStopped', { service: state.service })
    case 'notCreated': return taskT('pageNotCreated', { service: state.service })
    default: return null
  }
}

// Under each page of `list` that will not open, why.
export function annotatePages(list: HTMLElement, pages: ServiceUrl[], worktree: WorktreeRef): void {
  void invoke<PageState[]>('worktree_page_states', { worktreePath: worktree.path, pages }).catch(() => [] as PageState[]).then(states => {
    if (!Array.isArray(states)) return
    const rows = list.querySelectorAll<HTMLElement>('.tasks-url-row')
    rows.forEach((row, index) => {
      const state = states[index]
      const text = state ? textOf(state) : null
      if (text) row.after(Object.assign(document.createElement('div'), { className: 'tasks-url-why', textContent: text }))
    })
  })
}

// Main's addresses this worktree answers with its own; hidden when none.
export function ownNamesNote(worktree: WorktreeRef): HTMLElement {
  const note = Object.assign(document.createElement('div'), { className: 'tasks-own-names db-detail-hint', hidden: true })
  void invoke<OwnName[]>('worktree_own_names', { worktreePath: worktree.path }).catch(() => [] as OwnName[]).then(names => {
    if (!Array.isArray(names) || !names.length) return
    const lines: string[] = []
    for (const name of names) lines.push(`${name.host}${name.path} → ${name.own}${name.path}`)
    note.textContent = `${taskT('ownNamesIntro')}\n${lines.join('\n')}`
    note.hidden = false
  })
  return note
}
