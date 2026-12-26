import { invoke } from '@tauri-apps/api/core'
import type { AgentAttention } from './agentDockState'
import { everyWhileVisible } from '../../ui/helpers/everyWhileVisible'
import { createListenerScope } from '../../adapters/listenerScope'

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

// The daemon tells each change (`activity.subscribe`, relayed as
// `terminal-activity`). It is asked once when following starts, and again now
// and then while the window can be seen, in case a change was told while
// reconnecting to it.
const ASK_AGAIN_EVERY_MS = 30_000
const followers = new Map<string, Set<(state: TerminalActivity) => void>>()
let stopFollowing: (() => void) | null = null

interface Listed { id: string; activity?: Activity; attention?: Attention }
interface Told { pty_id: string; activity?: Activity; attention?: Attention }

function hand(id: string, activity: Activity | undefined, attention: Attention | undefined): void {
  const state: TerminalActivity = { activity: activity ?? 'idle', attention: attention ?? null }
  followers.get(id)?.forEach(follow => follow(state))
}

async function ask(): Promise<void> {
  const listed = await invoke<Listed[]>('pty_list').catch(() => [] as Listed[])
  for (const terminal of listed) hand(terminal.id, terminal.activity, terminal.attention)
}

function startFollowing(): () => void {
  const scope = createListenerScope()
  void scope.listen<Told>('terminal-activity', event => hand(event.payload.pty_id, event.payload.activity, event.payload.attention))
  const stopAsking = everyWhileVisible(() => { void ask() }, ASK_AGAIN_EVERY_MS)
  void ask()
  return () => {
    stopAsking()
    scope.close()
  }
}

/// Calls `follow` with what the daemon says of terminal `id`, until stopped.
export function followActivity(id: string, follow: (state: TerminalActivity) => void): () => void {
  const following = followers.get(id) ?? new Set()
  following.add(follow)
  followers.set(id, following)
  stopFollowing ??= startFollowing()
  return () => {
    following.delete(follow)
    if (following.size === 0) followers.delete(id)
    const isNobodyFollowing = followers.size === 0
    if (isNobodyFollowing && stopFollowing !== null) {
      stopFollowing()
      stopFollowing = null
    }
  }
}
