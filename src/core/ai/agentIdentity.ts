// How an agent is called on screen. Which agent runs in a terminal is the
// daemon's to say (`bento_sessions::running`, read from the process); this only
// words it.

// Agent command → display name.
export const AGENT_NAMES: Record<string, string> = {
  'claude':    'Claude Code',
  'opencode':  'OpenCode',
  'codex':     'Codex',
  'cursor':    'Cursor',
  'aider':     'Aider',
  'gemini':    'Gemini CLI',
  'continue':  'Continue',
  'cline':     'Cline',
  'goose':     'Goose',
}

// The name + cmd a terminal's slot should have after `detected` is run in it.
// cmd ALWAYS follows the latest agent so it stays consistent with the session
// captured for that same agent — mixing a previous agent's cmd with a new
// agent's session id yields e.g. `opencode --session <codex-id>`. The display
// name only auto-updates while the slot still has its default name.
export function resolveAgentIdentity(
  currentName: string,
  defaultName: string,
  detected: string,
): { name: string; cmd: string } {
  const name = currentName === defaultName ? (AGENT_NAMES[detected] ?? currentName) : currentName
  return { name, cmd: detected }
}
