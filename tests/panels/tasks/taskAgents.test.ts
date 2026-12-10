import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { agentChip, loadTaskAgents } from '../../../src/panels/tasks/taskAgents'

// Which agents work in each task, and what they are doing, is the core's
// (`bento_core::task_of`, `bento_core::activity`); the row only words it.
describe('the agents of a task', () => {
  beforeEach(() => { invoke.mockReset() })

  it('are asked to the daemon for the tasks on screen', async () => {
    invoke.mockResolvedValue({ '/r/a': [{ id: 'pty-1', agent: 'claude', activity: 'working', attention: null }] })

    const agents = await loadTaskAgents(['/r/a', '/r/b'])

    expect(invoke).toHaveBeenCalledWith('task_agents', { paths: ['/r/a', '/r/b'] })
    expect(agents['/r/a'][0].agent).toBe('claude')
  })

  it('are none when the daemon does not answer', async () => {
    invoke.mockRejectedValue(new Error('no daemon'))

    expect(await loadTaskAgents(['/r/a'])).toEqual({})
  })

  it('say first that one calls for the user', () => {
    expect(agentChip({ id: '1', agent: 'claude', activity: 'waiting', attention: 'bell' })).toEqual({ text: 'claude · te llama', tone: 'calling' })
    expect(agentChip({ id: '1', agent: 'codex', activity: 'waiting', attention: 'waiting' })).toEqual({ text: 'codex · esperándote', tone: 'waiting' })
    expect(agentChip({ id: '1', agent: 'codex', activity: 'working', attention: null })).toEqual({ text: 'codex · trabajando', tone: 'working' })
    expect(agentChip({ id: '1', agent: 'codex', activity: 'idle', attention: null })).toEqual({ text: 'codex', tone: 'quiet' })
  })
})
