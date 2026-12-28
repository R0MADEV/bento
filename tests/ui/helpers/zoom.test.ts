// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { ZOOM_REGION, zoomOf } from '../../../src/ui/helpers/zoom'

describe('ZOOM_REGION', () => {
  it('selects what was marked a zoom region', () => {
    const region = document.createElement('div')
    region.dataset.zoomRegion = 'review.sidebar'
    expect(region.matches(ZOOM_REGION)).toBe(true)
    expect(document.createElement('div').matches(ZOOM_REGION)).toBe(false)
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
