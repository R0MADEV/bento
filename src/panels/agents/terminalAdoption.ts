// Desktop agent terminals always get this prefix (see addAgent), so a daemon
// terminal carrying it already belongs to some panel — the main hub or a
// worktree's — and must not be pulled into another one.
const DESKTOP_AGENT_PREFIX = 'pty-agent-'

// Whether a panel should take over a daemon terminal it doesn't track. Only
// the main hub adopts, and only what was opened outside the desktop (phone, CLI).
export function shouldAdoptTerminal(id: string, knownIds: Set<string>, adopts: boolean): boolean {
  if (!adopts) return false
  if (knownIds.has(id)) return false
  return !id.startsWith(DESKTOP_AGENT_PREFIX)
}
