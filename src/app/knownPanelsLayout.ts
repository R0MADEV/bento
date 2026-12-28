// A saved workspace layout may name panels of a type the app no longer has.
// Dockview refuses the whole layout over one of them, so they are taken out
// first: from the panels, from their groups, and a group left empty goes too,
// its room given to a neighbour.

interface GroupState { id: string; views: string[]; activeView?: string }
interface GridNode { type: 'leaf' | 'branch'; data: GroupState | GridNode[]; size?: number }
interface PanelState { id: string; contentComponent?: string }
interface Layout { grid: { root: GridNode }; panels: Record<string, PanelState>; activeGroup?: string }

function isLayout(value: unknown): value is Layout {
  if (!value || typeof value !== 'object') return false
  const candidate = value as Partial<Layout>
  return typeof candidate.panels === 'object' && candidate.panels !== null && typeof candidate.grid?.root === 'object'
}

// `terminal-2` is a terminal: the type is the id without its number.
function typeOf(panel: PanelState): string {
  return panel.contentComponent ?? panel.id.replace(/-\d+$/, '')
}

function prunedGroup(group: GroupState, kept: Set<string>): GroupState | null {
  const views: string[] = []
  for (const view of group.views) {
    if (kept.has(view)) views.push(view)
  }
  if (views.length === 0) return null
  const activeView = group.activeView && views.includes(group.activeView) ? group.activeView : views[0]
  return { ...group, views, activeView }
}

function prunedChildren(children: GridNode[], kept: Set<string>): GridNode[] {
  const pruned: GridNode[] = []
  let freed = 0
  for (const child of children) {
    const node = prunedNode(child, kept)
    if (!node) {
      freed += child.size ?? 0
      continue
    }
    pruned.push(node)
  }
  const receiver = pruned[pruned.length - 1]
  if (receiver && freed > 0) pruned[pruned.length - 1] = { ...receiver, size: (receiver.size ?? 0) + freed }
  return pruned
}

function prunedNode(node: GridNode, kept: Set<string>): GridNode | null {
  if (node.type === 'leaf') {
    const group = prunedGroup(node.data as GroupState, kept)
    return group ? { ...node, data: group } : null
  }
  const children = prunedChildren(node.data as GridNode[], kept)
  if (children.length === 0) return null
  return { ...node, data: children }
}

/** `layout` without the panels whose type `isKnown` refuses; undefined when none is left. */
export function withKnownPanels(layout: unknown, isKnown: (type: string) => boolean): unknown {
  if (!isLayout(layout)) return layout
  const panels: Record<string, PanelState> = {}
  for (const [id, panel] of Object.entries(layout.panels)) {
    if (isKnown(typeOf(panel))) panels[id] = panel
  }
  const kept = new Set(Object.keys(panels))
  if (kept.size === Object.keys(layout.panels).length) return layout
  if (kept.size === 0) return undefined
  const root = prunedNode(layout.grid.root, kept)
  if (!root) return undefined
  return { ...layout, grid: { ...layout.grid, root }, panels }
}
