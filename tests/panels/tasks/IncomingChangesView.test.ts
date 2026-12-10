// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { buildIncomingChangesView } from '../../../src/panels/tasks/IncomingChangesView'
import type { PatchFile } from '../../../src/core/git/diffStats'

const note = (text: string): HTMLElement => Object.assign(document.createElement('p'), { textContent: text })

// As the core cuts and counts them (`bento_review::changes::patch_files`).
const FILES: PatchFile[] = [
  { file: 'src/a.ts', additions: 7, deletions: 2, chunk: 'diff --git a/src/a.ts b/src/a.ts\n+x\n', state: 'M' },
  { file: 'src/b.ts', additions: 1, deletions: 0, chunk: 'diff --git a/src/b.ts b/src/b.ts\n+y\n', state: 'A' },
]

describe('los cambios que entran', () => {
  it('enseña cada fichero con lo que cuenta el core, no con lo que se cuente aquí', () => {
    const view = buildIncomingChangesView(FILES, undefined, note)
    const names: string[] = []
    for (const name of view.querySelectorAll('.tasks-diff-name')) names.push(name.textContent ?? '')
    expect(names).toEqual(['src/a.ts', 'src/b.ts'])
    expect(view.querySelector('.tasks-diff-add')?.textContent).toBe('+7')
    expect(view.querySelector('.tasks-diff-del')?.textContent).toBe('-2')
  })

  it('solo los ficheros elegidos, si se eligieron', () => {
    const view = buildIncomingChangesView(FILES, ['src/b.ts'], note)
    expect(view.querySelectorAll('.tasks-diff-file')).toHaveLength(1)
    expect(view.querySelector('.tasks-diff-name')?.textContent).toBe('src/b.ts')
  })
})
