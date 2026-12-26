import { invoke } from '@tauri-apps/api/core'
import { taskT } from './i18n'
import { everyWhileVisible } from '../../ui/helpers/everyWhileVisible'
import { createListenerScope } from '../../adapters/listenerScope'

// The agents at work in each task, and what they are doing: which task a
// terminal works on and what it is doing are the core's (`bento_core::task_of`,
// `bento_core::activity`), the same for the CLI and the phone. The row only
// words them.

export interface TaskAgent {
  id: string
  agent: string
  /** How loud its chip is (`bento_core::activity::tone`). */
  tone: AgentTone
}

export function loadTaskAgents(paths: string[]): Promise<Record<string, TaskAgent[]>> {
  return invoke<Record<string, TaskAgent[]>>('task_agents', { paths }).catch(() => ({}))
}

export const AGENTS_SLOT = 'tasks-agents'
// Asked again when a terminal's activity is told (`terminal-activity`), once
// for a burst of them, and now and then in case one was missed.
const ASK_AFTER_TOLD_MS = 500
const ASK_AGAIN_EVERY_MS = 30_000

/// Keeps the agents in every row under `list` current until stopped.
export function followTaskAgents(list: HTMLElement): () => void {
  const refresh = async (): Promise<void> => {
    const slots = new Map<string, HTMLElement>()
    for (const slot of list.querySelectorAll<HTMLElement>(`.${AGENTS_SLOT}`)) {
      const path = slot.dataset.path
      if (path) slots.set(path, slot)
    }
    if (slots.size === 0) return
    const agents = await loadTaskAgents([...slots.keys()])
    for (const [path, slot] of slots) paintTaskAgents(slot, agents[path] ?? [])
  }
  let pending: ReturnType<typeof setTimeout> | null = null
  const refreshSoon = (): void => {
    if (pending !== null) return
    pending = setTimeout(() => { pending = null; void refresh() }, ASK_AFTER_TOLD_MS)
  }
  const scope = createListenerScope()
  void scope.listen('terminal-activity', refreshSoon)
  const stopAsking = everyWhileVisible(() => { void refresh() }, ASK_AGAIN_EVERY_MS)
  void refresh()
  return () => {
    stopAsking()
    scope.close()
    if (pending !== null) clearTimeout(pending)
  }
}

export type AgentTone = 'calling' | 'waiting' | 'working' | 'quiet'

const TONE_WORDS: Partial<Record<AgentTone, 'agentCalling' | 'agentWaiting' | 'agentWorking'>> = {
  calling: 'agentCalling',
  waiting: 'agentWaiting',
  working: 'agentWorking',
}

/// An agent and its tone in words. A tone this app does not know reads as quiet.
export function agentChip(agent: TaskAgent): { text: string; tone: AgentTone } {
  const words = TONE_WORDS[agent.tone]
  if (!words) return { text: agent.agent, tone: 'quiet' }
  return { text: `${agent.agent} · ${taskT(words)}`, tone: agent.tone }
}

/// Paints `agents` into a row's slot: one chip each, a button so the
/// keyboard reaches it too (the slot opens the task's terminal).
export function paintTaskAgents(slot: HTMLElement, agents: TaskAgent[]): void {
  const chips: HTMLElement[] = []
  for (const agent of agents) {
    const { text, tone } = agentChip(agent)
    const chip = document.createElement('button')
    chip.type = 'button'
    chip.className = `tasks-agent-chip tasks-agent-chip--${tone}`
    chip.textContent = text
    chips.push(chip)
  }
  slot.replaceChildren(...chips)
}
