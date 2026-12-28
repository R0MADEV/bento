// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { createTerminalFont } from '../../../src/panels/terminal/terminalFontZoom'

function inRegion(zoom: string): HTMLElement {
  const region = document.createElement('div')
  region.dataset.zoomRegion = 'tasks.dock'
  region.style.setProperty('--region-zoom', zoom)
  return region.appendChild(document.createElement('div'))
}

describe('a terminal in a zoomed region', () => {
  it('grows its font by the region zoom instead of being scaled', () => {
    const font = createTerminalFont(inRegion('1.5'), 13)
    expect(font.shown()).toBe(20)
    font.choose(16)
    expect(font.chosen()).toBe(16)
    expect(font.shown()).toBe(24)
  })

  it('follows the region when its zoom changes', () => {
    const root = inRegion('1')
    const font = createTerminalFont(root, 13)
    expect(font.shown()).toBe(13)
    root.parentElement!.style.setProperty('--region-zoom', '2')
    expect(font.shown()).toBe(26)
  })

  it('keeps the chosen size and the shown one within bounds', () => {
    const font = createTerminalFont(inRegion('4'), 13)
    font.choose(100)
    expect(font.chosen()).toBe(32)
    expect(font.shown()).toBe(64)
    font.choose(1)
    expect(font.chosen()).toBe(8)
  })
})
