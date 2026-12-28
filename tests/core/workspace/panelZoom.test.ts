// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { forgetGlobalZoom, savedRegionZoom, saveRegionZoom, zoomAfter } from '../../../src/core/workspace/panelZoom'

beforeEach(() => vi.stubGlobal('localStorage', makeLocalStorage()))

describe('each region zooms on its own', () => {
  it('steps in tenths with Cmd + and -, and Cmd 0 puts it back', () => {
    expect(zoomAfter('=', 1)).toBeCloseTo(1.1)
    expect(zoomAfter('+', 1.1)).toBeCloseTo(1.2)
    expect(zoomAfter('-', 1)).toBeCloseTo(0.9)
    expect(zoomAfter('0', 1.7)).toBe(1)
    expect(zoomAfter('k', 1.2)).toBeNull()
  })

  it('stays between half and four times', () => {
    expect(zoomAfter('-', 0.5)).toBe(0.5)
    expect(zoomAfter('=', 4)).toBe(4)
  })

  it('remembers each region apart', () => {
    saveRegionZoom('review.sidebar', 1.3)
    saveRegionZoom('tasks.dock', 0.8)
    expect(savedRegionZoom('review.sidebar')).toBeCloseTo(1.3)
    expect(savedRegionZoom('tasks.dock')).toBeCloseTo(0.8)
    expect(savedRegionZoom('review.center')).toBe(1)
    expect(localStorage.getItem('bento.zoom.region.review.sidebar')).toBe('1.3')
  })

  it('forgets the zoom of the whole app and of whole panels', () => {
    localStorage.setItem('bento.zoom', '1.4')
    localStorage.setItem('bento.zoom.panel.review-1', '1.2')
    localStorage.setItem('bento.zoom.region.review.sidebar', '1.2')
    forgetGlobalZoom()
    expect(localStorage.getItem('bento.zoom')).toBeNull()
    expect(localStorage.getItem('bento.zoom.panel.review-1')).toBeNull()
    expect(localStorage.getItem('bento.zoom.region.review.sidebar')).toBe('1.2')
  })

  it('forgets them once: a key under the old names written later is left alone', () => {
    forgetGlobalZoom()
    localStorage.setItem('bento.zoom', '1.4')
    forgetGlobalZoom()
    expect(localStorage.getItem('bento.zoom')).toBe('1.4')
  })
})
