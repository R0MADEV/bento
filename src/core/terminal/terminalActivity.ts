import { invoke } from '@tauri-apps/api/core'
import type { AgentAttention } from './agentDockState'
import { everyWhileVisible } from '../../ui/helpers/everyWhileVisible'

// Whether a terminal is working, waiting for the user or idle, and why it calls
// for them, is the core's to say (`bento_core::activity`), for the CLI and the
// phone too. The desktop asks the daemon and only words it its own way.

export type AgentStatus = 'idle' | 'working' | 'blocked'

export type Activity = 'idle' | 'working' | 'waiting'
export type Attention = 'bell' | 'waiting' | null

export interface TerminalActivity {
  activity: Activity
  attention: Attention
}

export function statusOf(activity: Activity): AgentStatus {
  if (activity === 'waiting') return 'blocked'
  return activity
}

export function attentionOf(attention: Attention): AgentAttention | undefined {
  if (attention === 'waiting') return 'blocked'
  return attention ?? undefined
}

// One question to the daemon for every terminal open here, every 2 s, while
// any of them is followed and the window can be seen.
const ASK_EVERY_MS = 2_000
const followers = new Map<string, Set<(state: TerminalActivity) => void>>()
let stopAsking: (() => void) | null = null

interface Listed { id: string; activity?: Activity; attention?: Attention }

async function ask(): Promise<void> {
  const listed = await invoke<Listed[]>('pty_list').catch(() => [] as Listed[])
  for (const terminal of listed) {
    const state: TerminalActivity = { activity: terminal.activity ?? 'idle', attention: terminal.attention ?? null }
    followers.get(terminal.id)?.forEach(follow => follow(state))
  }
}

/// Calls `follow` with what the daemon says of terminal `id`, until stopped.
export function followActivity(id: string, follow: (state: TerminalActivity) => void): () => void {
  const following = followers.get(id) ?? new Set()
  following.add(follow)
  followers.set(id, following)
  stopAsking ??= everyWhileVisible(() => { void ask() }, ASK_EVERY_MS)
  return () => {
    following.delete(follow)
    if (following.size === 0) followers.delete(id)
    const isNobodyFollowing = followers.size === 0
    if (isNobodyFollowing && stopAsking !== null) {
      stopAsking()
      stopAsking = null
    }
  }
}
