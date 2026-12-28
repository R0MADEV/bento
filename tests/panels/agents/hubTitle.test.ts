import { describe, expect, it } from 'vitest'
import { hubSidebarTitle } from '../../../src/panels/agents/hubTitle'

// In a task's dock the hub sits inside a sidebar already titled "Terminal":
// its own list, titled "Terminal" too, read as a terminal shown twice.
describe('the title of the agents hub list', () => {
  it('is the terminal panel title on its own', () => {
    expect(hubSidebarTitle(false)).toBe('Terminal')
  })

  it('names the agents inside a task dock, not the terminal again', () => {
    const inDock = hubSidebarTitle(true)
    expect(inDock).not.toBe('Terminal')
    expect(['Agentes', 'Agents']).toContain(inDock)
  })
})
