import { describe, expect, it } from 'vitest'
import { withKnownPanels } from '../../src/app/knownPanelsLayout'

const leaf = (id: string, views: string[], size: number) => ({ type: 'leaf', size, data: { id, views, activeView: views[0] } })

const panel = (id: string) => ({ id, contentComponent: id.replace(/-\d+$/, ''), title: id })

function layout(root: unknown, panelIds: string[]) {
  const panels: Record<string, unknown> = {}
  for (const id of panelIds) panels[id] = panel(id)
  return { grid: { root, width: 1000, height: 600, orientation: 'HORIZONTAL' }, panels, activeGroup: 'g1' }
}

const isKnown = (type: string): boolean => type !== 'diff'

describe('withKnownPanels', () => {
  it('leaves a layout whose panels all still exist as it was', () => {
    const saved = layout({ type: 'branch', size: 600, data: [leaf('g1', ['terminal-1'], 1000)] }, ['terminal-1'])
    expect(withKnownPanels(saved, isKnown)).toEqual(saved)
  })

  it('drops a panel of a type no longer registered, keeping the rest of its group', () => {
    const saved = layout({ type: 'branch', size: 600, data: [leaf('g1', ['diff-1', 'terminal-1'], 1000)] }, ['diff-1', 'terminal-1'])
    const kept = withKnownPanels(saved, isKnown) as ReturnType<typeof layout>
    expect(Object.keys(kept.panels)).toEqual(['terminal-1'])
    const group = (kept.grid.root as { data: Array<{ data: { views: string[]; activeView: string } }> }).data[0].data
    expect(group.views).toEqual(['terminal-1'])
    expect(group.activeView).toBe('terminal-1')
  })

  it('removes a group left empty and gives its room to its neighbour', () => {
    const saved = layout({ type: 'branch', size: 600, data: [leaf('g1', ['tasks-1'], 600), leaf('g2', ['diff-1'], 400)] }, ['tasks-1', 'diff-1'])
    const kept = withKnownPanels(saved, isKnown) as ReturnType<typeof layout>
    const children = (kept.grid.root as { data: Array<{ size: number; data: { id: string } }> }).data
    expect(children.length).toBe(1)
    expect(children[0].data.id).toBe('g1')
    expect(children[0].size).toBe(1000)
  })

  it('gives nothing to restore when every panel was of a removed type', () => {
    const saved = layout({ type: 'branch', size: 600, data: [leaf('g1', ['diff-1'], 1000)] }, ['diff-1'])
    expect(withKnownPanels(saved, isKnown)).toBeUndefined()
  })

  it('passes anything that is not a layout through untouched', () => {
    expect(withKnownPanels(null, isKnown)).toBeNull()
    expect(withKnownPanels('x', isKnown)).toBe('x')
  })
})
