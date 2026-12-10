export type RebaseAction = 'pick' | 'reword' | 'edit' | 'squash' | 'fixup' | 'drop'

export interface RebasePlanItem {
  action: RebaseAction
  hash: string
  short: string
  subject: string
  newMessage?: string
}

export interface RebasePreview {
  resultingCommits: number
  rewrittenCommits: number
  droppedCommits: number
  combinedCommits: number
  editedCommits: number
  warnings: string[]
  lines: string[]
}

export function previewRebase(items: RebasePlanItem[]): RebasePreview {
  const warnings: string[] = []
  const lines: string[] = []
  let resultingCommits = 0
  let droppedCommits = 0
  let combinedCommits = 0
  let editedCommits = 0

  items.forEach((item, index) => {
    if (item.action === 'drop') {
      droppedCommits++
      lines.push(`Eliminar ${item.short} · ${item.subject}`)
      return
    }
    if (item.action === 'fixup' || item.action === 'squash') {
      combinedCommits++
      const target = previousKept(items, index)
      if (!target) warnings.push(`${item.short} no tiene un commit anterior donde integrarse.`)
      lines.push(`${item.action === 'fixup' ? 'Integrar' : 'Combinar'} ${item.short} → ${target?.short ?? 'sin destino'}`)
      return
    }
    resultingCommits++
    if (item.action === 'edit' || item.action === 'reword') editedCommits++
    lines.push(`${keptVerb(item.action)} ${item.short} · ${item.newMessage || item.subject}`)
  })

  if (items.every(item => item.action === 'drop')) warnings.push('El plan eliminaría todos los commits de la tarea.')
  return {
    resultingCommits,
    rewrittenCommits: items.length - items.filter(item => item.action === 'pick').length,
    droppedCommits,
    combinedCommits,
    editedCommits,
    warnings: [...new Set(warnings)],
    lines,
  }
}

// The closest commit before `index` that the plan keeps, which a fixup/squash folds into.
function previousKept(items: RebasePlanItem[], index: number): RebasePlanItem | undefined {
  for (let i = index - 1; i >= 0; i--) {
    if (items[i].action !== 'drop') return items[i]
  }
  return undefined
}

function keptVerb(action: RebaseAction): string {
  if (action === 'pick') return 'Conservar'
  if (action === 'reword') return 'Renombrar'
  return 'Pausar'
}

export interface GitOperationEntry {
  id: string
  timestamp: number
  repository: string
  branch: string
  operation: string
  status: 'success' | 'error'
  detail: string
}

export function appendOperation(
  entries: GitOperationEntry[],
  entry: Omit<GitOperationEntry, 'id' | 'timestamp'>,
  now = Date.now(),
  limit = 100,
): GitOperationEntry[] {
  return [{ ...entry, id: `${now}-${entries.length}`, timestamp: now }, ...entries].slice(0, limit)
}

export async function mapWithConcurrency<T, R>(
  values: readonly T[],
  limit: number,
  worker: (value: T, index: number) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(values.length)
  let next = 0
  const runners = Array.from({ length: Math.min(Math.max(1, limit), values.length) }, async () => {
    while (next < values.length) {
      const index = next++
      results[index] = await worker(values[index], index)
    }
  })
  await Promise.all(runners)
  return results
}

/**
 * The list after dragging the item at `from` onto the row at `target`, dropping
 * it after that row when `after` is set. The index shifts once the dragged item
 * is lifted out, so a downward move lands one place earlier than it looks.
 */
export function reorderByDrop<T>(items: T[], from: number, target: number, after: boolean): T[] {
  const next = [...items]
  const [moved] = next.splice(from, 1)
  let at = target + (after ? 1 : 0)
  if (from < at) at--
  next.splice(at, 0, moved)
  return next
}

/** The list with two positions exchanged; unchanged if either is out of range. */
export function swapItems<T>(items: T[], a: number, b: number): T[] {
  const isOutOfRange = a < 0 || b < 0 || a >= items.length || b >= items.length
  if (isOutOfRange) return [...items]
  const next = [...items]
  ;[next[a], next[b]] = [next[b], next[a]]
  return next
}
