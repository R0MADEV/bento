// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../helpers/localStorage'
import { createCollapsibleSidebar } from '../../src/ui/collapsibleSidebar'
import { markZoomRegion, trackZoomRegions } from '../../src/ui/helpers/zoomRegions'
import { zoomOf } from '../../src/ui/helpers/zoom'

const frames = async (count = 3): Promise<void> => {
  for (let i = 0; i < count; i++) await new Promise(resolve => requestAnimationFrame(() => resolve(null)))
}

/** A panel as Docker, Jira, Notes… build theirs: the shared sidebar, its resizer and the content. */
function dockerLike(): { root: HTMLElement; sidebar: HTMLElement; content: HTMLElement } {
  const root = document.createElement('div')
  markZoomRegion(root, 'docker')
  const row = root.appendChild(document.createElement('div'))
  const cs = createCollapsibleSidebar({ storageKey: 'bento.docker.sidebar', title: 'Docker', container: row })
  const content = document.createElement('div')
  content.appendChild(document.createElement('div'))
  row.append(cs.element, cs.resizer, content)
  document.body.appendChild(root)
  return { root, sidebar: cs.element, content }
}

describe('every panel with the shared sidebar zooms column by column', () => {
  let stop: () => void
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.innerHTML = ''
    stop = trackZoomRegions(document)
  })
  afterEach(() => stop())

  it('makes its sidebar and its content two regions of the panel', async () => {
    const { sidebar, content } = dockerLike()
    await frames()
    expect(sidebar.dataset.zoomRegion).toBe('docker.sidebar')
    expect(content.dataset.zoomRegion).toBe('docker.content')
  })

  it('zooms only the sidebar after a click in it, never the content or the panel', async () => {
    const { root, sidebar, content } = dockerLike()
    await frames()
    sidebar.querySelector('.cs-sidebar-list')!.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    document.dispatchEvent(new KeyboardEvent('keydown', { key: '=', metaKey: true, cancelable: true, bubbles: true }))
    expect(zoomOf(sidebar)).toBeCloseTo(1.1)
    expect(zoomOf(content)).toBe(1)
    expect(zoomOf(root)).toBe(1)
  })

  it('marks a sidebar put in the page long after it was made', async () => {
    const root = document.createElement('div')
    markZoomRegion(root, 'notes')
    const row = root.appendChild(document.createElement('div'))
    const cs = createCollapsibleSidebar({ storageKey: 'bento.notes.sidebar', title: 'Notes', container: row })
    const content = document.createElement('div')
    row.append(cs.element, cs.resizer, content)
    await frames(5)
    expect(cs.element.dataset.zoomRegion).toBeUndefined()
    document.body.appendChild(root)
    await frames()
    expect(content.dataset.zoomRegion).toBe('notes.content')
  })

  it('does not watch the page frame after frame for it', async () => {
    const raf = vi.spyOn(globalThis, 'requestAnimationFrame')
    const cs = createCollapsibleSidebar({ storageKey: 'bento.x.sidebar', title: 'X', container: document.createElement('div') })
    void cs
    await frames(5)
    const callsWhileWaiting = raf.mock.calls.length
    raf.mockRestore()
    // The 5 frames this test waited for, and at most one of its own.
    expect(callsWhileWaiting).toBeLessThanOrEqual(6)
  })

  it('leaves alone a column the panel already named itself', async () => {
    const root = document.createElement('div')
    markZoomRegion(root, 'tasks')
    const row = root.appendChild(document.createElement('div'))
    const cs = createCollapsibleSidebar({ storageKey: 'bento.tasks.p1.sidebar', title: 'Tareas', container: row })
    const center = document.createElement('div')
    markZoomRegion(cs.element, 'tasks.sidebar')
    markZoomRegion(center, 'tasks.center')
    row.append(cs.element, cs.resizer, center)
    document.body.appendChild(root)
    await frames()
    expect(cs.element.dataset.zoomRegion).toBe('tasks.sidebar')
    expect(center.dataset.zoomRegion).toBe('tasks.center')
  })
})
