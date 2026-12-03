import { describe, expect, it } from 'vitest'
import { shouldAdoptTerminal } from '../../../src/panels/agents/terminalAdoption'

describe('shouldAdoptTerminal', () => {
  const known = new Set(['pty-agent-mine'])

  it('adopts a shell opened from the phone', () => {
    expect(shouldAdoptTerminal('pty-mobile-3', known, true)).toBe(true)
  })

  it('adopts a terminal opened from the CLI', () => {
    expect(shouldAdoptTerminal('pty-7', known, true)).toBe(true)
  })

  it('skips a terminal the panel already tracks', () => {
    expect(shouldAdoptTerminal('pty-agent-mine', known, true)).toBe(false)
  })

  it('skips an agent another desktop panel owns', () => {
    expect(shouldAdoptTerminal('pty-agent-other', known, true)).toBe(false)
  })

  it('adopts nothing in a panel that does not adopt (a worktree hub)', () => {
    expect(shouldAdoptTerminal('pty-mobile-3', known, false)).toBe(false)
    expect(shouldAdoptTerminal('pty-7', known, false)).toBe(false)
  })
})
