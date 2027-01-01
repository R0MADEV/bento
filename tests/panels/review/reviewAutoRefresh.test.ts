// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { wireAutoRefresh } from '../../../src/panels/review/reviewAutoRefresh'

describe('review auto refresh', () => {
  beforeEach(() => { vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  it('refreshes every few seconds once turned on, and stops when turned off', () => {
    const button = document.createElement('button')
    const tick = vi.fn()
    wireAutoRefresh(button, tick)
    vi.advanceTimersByTime(10_000)
    expect(tick).not.toHaveBeenCalled()
    button.click()
    expect(button.classList.contains('review-icon-btn--active')).toBe(true)
    vi.advanceTimersByTime(10_000)
    expect(tick).toHaveBeenCalledTimes(2)
    button.click()
    vi.advanceTimersByTime(10_000)
    expect(tick).toHaveBeenCalledTimes(2)
    expect(button.classList.contains('review-icon-btn--active')).toBe(false)
  })

  it('pauses while the panel is hidden and goes on when it shows', () => {
    const button = document.createElement('button')
    const tick = vi.fn()
    const auto = wireAutoRefresh(button, tick)
    button.click()
    auto.setVisible(false)
    vi.advanceTimersByTime(10_000)
    expect(tick).not.toHaveBeenCalled()
    auto.setVisible(true)
    vi.advanceTimersByTime(5_000)
    expect(tick).toHaveBeenCalledTimes(1)
    auto.dispose()
    vi.advanceTimersByTime(10_000)
    expect(tick).toHaveBeenCalledTimes(1)
  })
})
