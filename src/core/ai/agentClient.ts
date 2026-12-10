// What gets sent to an agent and how it's trimmed to fit: context,
// history, secret redaction and which session can be resumed. Pure — the
// launch lives in `adapters/agentRunner`.

import type { AgentType } from './config'

export type { AgentType }

export interface AgentMessage {
  role: string
  content: string
}

export interface AgentParams {
  agent: AgentType
  message: string
  history: AgentMessage[]
  projectPath: string
  sessionId?: string | null
  customExecutable?: string
  customArgs?: string[]
  diff?: string
  lexisSnippets?: string[]
}

export interface AgentHandle {
  requestId: string
  ready: Promise<void>
  completed: Promise<void>
  cancel: () => Promise<void>
  unlisten: () => void
}

export const MAX_CONTEXT_CHARS = 40_000
const HISTORY_RESERVE = Math.floor(MAX_CONTEXT_CHARS * 0.3)
// Secrets are masked by the core on the way to any agent
// (`bento_review::secrets`), and in what an agent reports it used.

export function truncateHistory(history: AgentMessage[], budget = HISTORY_RESERVE): AgentMessage[] {
  let chars = 0
  const result: AgentMessage[] = []
  for (const message of [...history].reverse()) {
    const clean = { role: message.role, content: message.content }
    const next = chars + clean.content.length
    if (next > budget) break
    chars = next
    result.unshift(clean)
  }
  return result
}

export function buildContext(params: AgentParams): { message: string; history: AgentMessage[] } {
  const budget = MAX_CONTEXT_CHARS - HISTORY_RESERVE
  const pieces: string[] = []
  for (const raw of [params.message, params.diff ?? '', ...(params.lexisSnippets ?? [])]) {
    const piece = raw
    if (!piece) continue
    pieces.push(piece)
  }
  const marker = '\n[context truncated]'
  let message = ''
  for (const piece of pieces) {
    const separator = message ? '\n\n' : ''
    const available = budget - message.length - separator.length
    if (piece.length <= available) {
      message += separator + piece
      continue
    }
    const sliceLength = available - marker.length
    message += separator + (sliceLength > 0 ? piece.slice(0, sliceLength) : '') + marker
    break
  }
  return { message, history: truncateHistory(params.history) }
}
