// @vitest-environment happy-dom
import { describe, it, expect, vi } from 'vitest'
import { OPEN_WEB_EVENT, onWebTabRequest, requestWebTab } from '../../../src/core/web/openRequests'

describe('openRequests', () => {
  it('keeps a request made before the web panel exists and hands it over when it listens', () => {
    requestWebTab({ url: 'http://localhost:3001', session: '/w/a' })
    const got = vi.fn()
    const stop = onWebTabRequest(got)
    expect(got).toHaveBeenCalledWith({ url: 'http://localhost:3001', session: '/w/a' })
    stop()
  })

  it('hands a request straight to the panel that listens, once', () => {
    const got = vi.fn()
    const stop = onWebTabRequest(got)
    requestWebTab({ url: 'https://a.com/' })
    expect(got).toHaveBeenCalledTimes(1)
    stop()
  })

  it('stops handing requests after the panel stops listening', () => {
    const got = vi.fn()
    onWebTabRequest(got)()
    requestWebTab({ url: 'https://a.com/' })
    expect(got).not.toHaveBeenCalled()
    const later = vi.fn()
    onWebTabRequest(later)()
  })

  it('asks the workspace to show the web panel', () => {
    const shown = vi.fn()
    window.addEventListener(OPEN_WEB_EVENT, shown)
    const stop = onWebTabRequest(() => {})
    requestWebTab({ url: 'https://a.com/' })
    expect(shown).toHaveBeenCalledTimes(1)
    window.removeEventListener(OPEN_WEB_EVENT, shown)
    stop()
  })
})
