import { invoke } from '@tauri-apps/api/core'

// Told when a worktree is deleted from this window, so every panel holding
// that worktree's browser closes it; its browser data (cookies, sessions,
// storage, cache) goes with it.
export const WORKTREE_REMOVED = 'bento:worktree-removed'

export function announceWorktreeRemoved(path: string): void {
  window.dispatchEvent(new CustomEvent<string>(WORKTREE_REMOVED, { detail: path }))
  invoke('web_sessions_prune').catch(() => {})
}

export function onWorktreeRemoved(listener: (path: string) => void): () => void {
  const handler = (event: Event): void => listener((event as CustomEvent<string>).detail)
  window.addEventListener(WORKTREE_REMOVED, handler)
  return () => window.removeEventListener(WORKTREE_REMOVED, handler)
}
