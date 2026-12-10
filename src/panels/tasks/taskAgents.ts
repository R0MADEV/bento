import { invoke } from '@tauri-apps/api/core'
import type { Activity, Attention } from '../../core/terminal/terminalActivity'
import { taskT } from './i18n'

// The agents at work in each task, and what they are doing: which task a
// terminal works on and what it is doing are the core's (`bento_core::task_of`,
// `bento_core::activity`), the same for the CLI and the phone. The row only
// words them.

export interface TaskAgent {
  id: string
  agent: string
  activity: Activity
  attention: Attention
}

export function loadTaskAgents(paths: string[]): Promise<Record<string, TaskAgent[]>> {
  return invoke<Record<string, TaskAgent[]>>('task_agents', { paths }).catch(() => ({}))
}

export const AGENTS_SLOT = 'tasks-agents'
const AGENTS_REFRESH_MS = 3000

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
  const timer = setInterval(() => { void refresh() }, AGENTS_REFRESH_MS)
  void refresh()
  return () => clearInterval(timer)
}

export type AgentTone = 'calling' | 'waiting' | 'working' | 'quiet'

/// An agent and what it is doing, calling for the user first.
export function agentChip(agent: TaskAgent): { text: string; tone: AgentTone } {
  if (agent.attention === 'bell') return { text: `${agent.agent} · ${taskT('agentCalling')}`, tone: 'calling' }
  if (agent.attention === 'waiting') return { text: `${agent.agent} · ${taskT('agentWaiting')}`, tone: 'waiting' }
  if (agent.activity === 'working') return { text: `${agent.agent} · ${taskT('agentWorking')}`, tone: 'working' }
  return { text: agent.agent, tone: 'quiet' }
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
