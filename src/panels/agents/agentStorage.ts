import { invoke } from '@tauri-apps/api/core'

// herdr-style split: the small, critical resume metadata (agent list + session
// refs) is persisted separately from the large, optional scrollback history, so
// a huge/over-quota snapshot can never evict or corrupt the resume info.
//  1. resume metadata (name/cwd/cmd/sessionId) → localStorage. Tiny, always fits.
//  2. scrollback history → a file (agent_history), off the browser quota, so a
//     huge scrollback can never evict the resume list. Best-effort, async.
export interface SavedSession { name: string; cwd: string; cmd?: string; sessionId?: string; ptyId?: string; configDir?: string }

export function readSavedSessions(key: string): SavedSession[] {
  try { return JSON.parse(localStorage.getItem(key) ?? '[]') as SavedSession[] }
  catch { return [] }
}

export function writeSavedSessions(key: string, sessions: SavedSession[]): void {
  try { localStorage.setItem(key, JSON.stringify(sessions)) }
  catch { /* metadata is tiny; nothing we can do if even this fails */ }
}

export function saveHistory(scope: string, history: string[]): void {
  void invoke('agent_history_save', { scope, content: JSON.stringify(history) }).catch(() => {})
}

/// A missing or corrupt history just means agents restore without their old scrollback.
export function loadHistory(scope: string): Promise<string[]> {
  return invoke<string>('agent_history_load', { scope })
    .then(json => { try { return JSON.parse(json) as string[] } catch { return [] } })
    .catch(() => [] as string[])
}

/// One-time migration: drop the pre-file scrollback key from localStorage.
export function dropLegacyHistory(scope: string): void {
  try { localStorage.removeItem(`${scope}.history`) } catch { /* ignore */ }
}
