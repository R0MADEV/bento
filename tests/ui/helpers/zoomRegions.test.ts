// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { markPanelZoomRegion, markZoomRegion, trackZoomRegions, ZOOM_CHANGE } from '../../../src/ui/helpers/zoomRegions'
import { zoomOf } from '../../../src/ui/helpers/zoom'
import { markSidebarColumns } from '../../../src/ui/helpers/sidebarZoomRegions'

const press = (key: string, target: EventTarget = document): KeyboardEvent => {
  const e = new KeyboardEvent('keydown', { key, metaKey: true, cancelable: true, bubbles: true })
  target.dispatchEvent(e)
  return e
}

function reviewLike(): { sidebar: HTMLElement; center: HTMLElement; dock: HTMLElement; wrapper: HTMLElement } {
  const wrapper = document.createElement('div')
  const body = wrapper.appendChild(document.createElement('div'))
  const sidebar = body.appendChild(document.createElement('div'))
  const center = body.appendChild(document.createElement('div'))
  const dock = body.appendChild(document.createElement('div'))
  for (const el of [sidebar, center, dock]) el.appendChild(document.createElement('div'))
  markZoomRegion(wrapper, 'review')
  markZoomRegion(sidebar, 'review.sidebar')
  markZoomRegion(center, 'review.center')
  markZoomRegion(dock, 'review.dock')
  document.body.appendChild(wrapper)
  return { sidebar, center, dock, wrapper }
}

describe('each region of a view zooms on its own', () => {
  let stop: () => void
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.innerHTML = ''
    stop = trackZoomRegions(document)
  })
  afterEach(() => stop())

  it('zooms only the region the focus is in', () => {
    const { sidebar, center, dock } = reviewLike()
    const input = sidebar.firstElementChild!.appendChild(document.createElement('input'))
    input.focus()
    const e = press('=', input)
    expect(e.defaultPrevented).toBe(true)
    expect(zoomOf(input)).toBeCloseTo(1.1)
    expect(zoomOf(center.firstElementChild)).toBe(1)
    expect(zoomOf(dock.firstElementChild)).toBe(1)
    expect(localStorage.getItem('bento.zoom.region.review.sidebar')).toBe('1.1')
  })

  it('without focus, zooms the region last clicked', () => {
    const { sidebar, dock } = reviewLike()
    ;(document.activeElement as HTMLElement | null)?.blur()
    dock.firstElementChild!.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    press('-')
    expect(zoomOf(dock.firstElementChild)).toBeCloseTo(0.9)
    expect(zoomOf(sidebar.firstElementChild)).toBe(1)
    press('0')
    expect(zoomOf(dock.firstElementChild)).toBe(1)
    expect(localStorage.getItem('bento.zoom.region.review.dock')).toBeNull()
  })

  it('leaves the region box alone: only the vars its content reads change', () => {
    const { center } = reviewLike()
    center.firstElementChild!.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    press('=')
    expect(center.style.getPropertyValue('--region-zoom')).toBe('1.1')
    expect(Number(center.style.getPropertyValue('--region-unzoom'))).toBeCloseTo(1 / 1.1)
    expect(center.style.width).toBe('')
    expect(center.style.height).toBe('')
    expect(center.style.transform).toBe('')
    expect(center.hasAttribute('data-zoomed')).toBe(true)
  })

  it('does not zoom a view made of columns as a whole', () => {
    const { wrapper } = reviewLike()
    wrapper.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    const e = press('=')
    expect(e.defaultPrevented).toBe(false)
    expect(zoomOf(wrapper)).toBe(1)
  })

  it('a panel without columns is one region', () => {
    const wrapper = document.body.appendChild(document.createElement('div'))
    const content = wrapper.appendChild(document.createElement('div'))
    markZoomRegion(wrapper, 'agents')
    content.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    press('=')
    expect(zoomOf(content)).toBeCloseTo(1.1)
  })

  it('starts at the zoom it remembers and tells terminals it changed', () => {
    localStorage.setItem('bento.zoom.region.terminal', '1.3')
    const wrapper = document.body.appendChild(document.createElement('div'))
    markZoomRegion(wrapper, 'terminal')
    expect(zoomOf(wrapper)).toBeCloseTo(1.3)
    const heard = vi.fn()
    document.addEventListener(ZOOM_CHANGE, heard)
    wrapper.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    press('=')
    document.removeEventListener(ZOOM_CHANGE, heard)
    expect(heard).toHaveBeenCalledTimes(1)
  })

  it('a panel with columns does not start at a zoom it kept as a whole', () => {
    localStorage.setItem('bento.zoom.region.review', '1.3')
    const panel = document.createElement('div')
    markZoomRegion(panel.appendChild(document.createElement('div')), 'review.sidebar')
    markPanelZoomRegion(panel, 'review')
    expect(panel.dataset.zoomRegion).toBe('review')
    expect(zoomOf(panel)).toBe(1)
  })

  it('a panel built on the shared sidebar has columns too, marked later', () => {
    localStorage.setItem('bento.zoom.region.docker', '1.3')
    const panel = document.createElement('div')
    panel.appendChild(Object.assign(document.createElement('div'), { className: 'cs-sidebar' }))
    markPanelZoomRegion(panel, 'docker')
    expect(zoomOf(panel)).toBe(1)
  })

  it('a panel without columns starts at the zoom it kept', () => {
    localStorage.setItem('bento.zoom.region.agents', '1.3')
    const panel = document.createElement('div')
    markPanelZoomRegion(panel, 'agents')
    expect(zoomOf(panel)).toBeCloseTo(1.3)
  })

  it('drops the whole panel\'s zoom once a panel loaded later shows its columns', async () => {
    // The agents hub loads lazily: marked while still an empty box, it took
    // the whole panel's zoom, and its columns zoomed again inside it. Its
    // terminal undid only its column's, so xterm placed clicks in other cells.
    localStorage.setItem('bento.zoom.region.agents', '1.3')
    const panel = document.createElement('div')
    document.body.appendChild(panel)
    markPanelZoomRegion(panel, 'agents')
    expect(zoomOf(panel)).toBeCloseTo(1.3)
    const row = panel.appendChild(document.createElement('div'))
    const sidebar = row.appendChild(Object.assign(document.createElement('div'), { className: 'cs-sidebar' }))
    const content = row.appendChild(document.createElement('div'))
    markSidebarColumns(sidebar, 'bento.agents.sidebar')
    await new Promise(resolve => requestAnimationFrame(resolve))
    expect(zoomOf(panel)).toBe(1)
    expect(panel.hasAttribute('data-zoomed')).toBe(false)
    expect(content.dataset.zoomRegion).toBe('agents.content')
    // What it kept stays, in case the panel is ever column-less again.
    expect(localStorage.getItem('bento.zoom.region.agents')).toBe('1.3')
  })

  it('ignores keys outside any region and without Cmd', () => {
    reviewLike()
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    expect(press('=').defaultPrevented).toBe(false)
  })
})

describe('the zoom scales a region content, not its box', () => {
  const css = readFileSync('src/styles.css', 'utf8')
  it('zooms the children of a region and keeps terminals at their own scale', () => {
    expect(css).toMatch(/\[data-zoom-region\]\s*>\s*\*\s*\{[^}]*zoom:\s*var\(--region-zoom,\s*1\)/)
    // Undone on the terminal's panel, the element its columns are measured
    // on: undone on the xterm inside it, the panel stayed zoomed and a 1.22
    // zoom fitted 168 columns where 205 fit.
    expect(css).toMatch(/\[data-zoom-region\][^{]*\.terminal-panel\s*\{[^}]*zoom:\s*var\(--region-unzoom,\s*1\)/)
    expect(css).toMatch(/\[data-zoom-region\]\s*>\s*\.terminal-panel\s*\{\s*zoom:\s*1;/)
    expect(css).not.toMatch(/\.xterm\s*\{\s*zoom:\s*var\(--region-unzoom/)
    expect(css).toMatch(/\[data-zoom-region\]\[data-zoomed\]\s*\{[^}]*overflow:\s*auto/)
    expect(css).not.toMatch(/panel-zoom-host/)
  })
})
