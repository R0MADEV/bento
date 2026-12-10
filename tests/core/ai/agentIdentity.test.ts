import { describe, it, expect } from 'vitest'
import { resolveAgentIdentity } from '../../../src/core/ai/agentIdentity'

describe('resolveAgentIdentity', () => {
  // The bug this guards: running opencode then codex in the SAME terminal kept
  // cmd='opencode' while the codex session got captured → `opencode --session
  // <codex-id>` → "Invalid session ID". cmd must always follow the latest agent.
  it('always updates cmd to the latest agent run in the terminal', () => {
    expect(resolveAgentIdentity('OpenCode', 'Agent 1', 'codex').cmd).toBe('codex')
    expect(resolveAgentIdentity('Codex', 'Agent 1', 'opencode').cmd).toBe('opencode')
  })

  it('auto-names only while the slot still has its default name', () => {
    expect(resolveAgentIdentity('Agent 1', 'Agent 1', 'codex')).toEqual({ name: 'Codex', cmd: 'codex' })
    expect(resolveAgentIdentity('My name', 'Agent 1', 'opencode')).toEqual({ name: 'My name', cmd: 'opencode' })
  })

  it('keeps the current name if the detected cmd has no known display name', () => {
    expect(resolveAgentIdentity('Agent 1', 'Agent 1', 'weird')).toEqual({ name: 'Agent 1', cmd: 'weird' })
  })
})
