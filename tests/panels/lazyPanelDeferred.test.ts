// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { lazyPanel } from '../../src/panels/lazyPanel'

const instance = () => ({ element: document.createElement('div') })

// Every saved panel started loading at startup, the ones in hidden tabs
// included: their lists, diffs and polls ran for something nobody was seeing.
describe('a deferred panel', () => {
  it('waits while its tab is hidden and loads when it is first shown', async () => {
    const load = vi.fn(async () => instance())
    const panel = lazyPanel(load, { deferWhileHidden: true })
    panel.onVisibilityChange?.(false)
    await Promise.resolve()
    await Promise.resolve()
    expect(load).not.toHaveBeenCalled()

    panel.onVisibilityChange?.(true)
    panel.onVisibilityChange?.(false)
    panel.onVisibilityChange?.(true)
    await Promise.resolve()
    expect(load).toHaveBeenCalledTimes(1)
  })

  it('loads on its own when nobody says it is hidden', async () => {
    const load = vi.fn(async () => instance())
    lazyPanel(load, { deferWhileHidden: true })
    await Promise.resolve()
    expect(load).toHaveBeenCalledTimes(1)
  })

  it('never loads once closed while hidden', async () => {
    const load = vi.fn(async () => instance())
    const panel = lazyPanel(load, { deferWhileHidden: true })
    panel.onVisibilityChange?.(false)
    panel.dispose?.()
    panel.onVisibilityChange?.(true)
    await Promise.resolve()
    expect(load).not.toHaveBeenCalled()
  })
})
