// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

const { dispose } = vi.hoisted(() => ({ dispose: vi.fn() }))
vi.mock('../../../src/panels/agents/AgentsPanel', () => ({
  createAgentsPanel: () => ({ element: document.createElement('div'), fit: () => {}, dispose }),
}))

import { agentsPanelDefinition } from '../../../src/panels/agents/definition'

// Closed before its code had loaded, the hub was created anyway and never
// let go: its terminals, its poll and its listeners lived on.
describe('the terminals panel', () => {
  it('closed while loading is disposed as soon as it is created', async () => {
    const panel = agentsPanelDefinition().create({ projectPath: '/r' } as never)
    panel.dispose?.()
    await vi.waitFor(() => expect(dispose).toHaveBeenCalledOnce())
  })
})
