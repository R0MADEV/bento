import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import type { EventCallback } from '@tauri-apps/api/event'
import type { Terminal } from 'xterm'

type ListenTo = <T>(eventName: string, handler: EventCallback<T>) => void

// A path as the shell reads it: single-quoted only when it holds a special character.
function shellQuote(path: string): string {
  const needsQuotes = /[ "'\\$`!#&;()|<>]/.test(path)
  if (!needsQuotes) return path
  return `'${path.replace(/'/g, "'\\''")}'`
}

// Drag files/folders from Finder → paste shell-quoted paths at the cursor.
// Uses tauri://drag-drop (dragDropEnabled: true) to get real OS paths. Every
// terminal hears the drop, so only the one actually under the cursor takes it:
// agent terminals are stacked on the same rect (inactive ones just hidden), so
// a rect check let all of them paste. Hit testing skips hidden elements.
export function pasteDroppedPaths(listenTo: ListenTo, root: HTMLElement, id: string): void {
  listenTo<{ paths: string[]; position: { x: number; y: number } }>('tauri://drag-drop', event => {
    const { paths, position } = event.payload
    if (!paths.length) return
    const target = document.elementFromPoint(position.x, position.y)
    const isOver = target !== null && root.contains(target)
    if (!isOver) return
    invoke('pty_write', { id, data: paths.map(shellQuote).join(' ') }).catch(() => {})
  })
}

// What is selected goes to the clipboard at once, with a short notice.
export function copyOnSelect(term: Terminal, root: HTMLElement): void {
  term.onSelectionChange(() => {
    const sel = term.getSelection()
    if (!sel) return
    navigator.clipboard.writeText(sel).then(() => {
      const existing = root.querySelector('.term-copy-toast')
      if (existing) return
      const toast = document.createElement('div')
      toast.className = 'term-toast term-copy-toast'
      toast.textContent = i18nT('terminal.copied')
      root.appendChild(toast)
      setTimeout(() => toast.remove(), 1500)
    }).catch(() => {})
  })
}
