// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { toLayoutPixels, zoomOf } from '../../../src/ui/helpers/zoom'

describe('toLayoutPixels', () => {
  it('converts viewport coordinates to coordinates inside a zoomed region', () => {
    expect(toLayoutPixels(300, 1.5)).toBe(200)
  })

  it('leaves coordinates unchanged at the default zoom', () => {
    expect(toLayoutPixels(300, 1)).toBe(300)
  })
})

describe('zoomOf', () => {
  it('is the zoom of the region the element is in', () => {
    const region = document.createElement('div')
    region.dataset.zoomRegion = 'review.sidebar'
    region.style.setProperty('--region-zoom', '1.2')
    const inner = document.createElement('span')
    region.appendChild(document.createElement('div')).appendChild(inner)
    expect(zoomOf(inner)).toBeCloseTo(1.2)
  })

  it('is 1 outside any region', () => {
    expect(zoomOf(document.createElement('div'))).toBe(1)
    expect(zoomOf(null)).toBe(1)
  })
})
