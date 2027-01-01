// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { createPanelRequests } from '../../../src/core/workspace/panelRequests'

describe('panel requests', () => {
  it('tells the workspace to show the panel and hands the request to it', () => {
    const shown = vi.fn()
    window.addEventListener('bento:test-open', shown)
    const requests = createPanelRequests<string>('bento:test-open')
    const got = vi.fn()
    const stop = requests.on(got)
    requests.request('feat/login')
    expect(got).toHaveBeenCalledWith('feat/login')
    expect(shown).toHaveBeenCalledTimes(1)
    stop()
    window.removeEventListener('bento:test-open', shown)
  })

  it('keeps a request made before the panel exists until it listens', () => {
    const requests = createPanelRequests<string>('bento:test-wait')
    requests.request('first')
    requests.request('second')
    const got = vi.fn()
    requests.on(got)
    expect(got.mock.calls).toEqual([['first'], ['second']])
  })

  it('a panel closed no longer gets requests', () => {
    const requests = createPanelRequests<string>('bento:test-closed')
    const closed = vi.fn()
    const stop = requests.on(closed)
    stop()
    const open = vi.fn()
    requests.on(open)
    requests.request('x')
    expect(closed).not.toHaveBeenCalled()
    expect(open).toHaveBeenCalledWith('x')
  })
})
