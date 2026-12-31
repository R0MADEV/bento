// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { PULSE_CLASS, PULSE_EVERY_MS, startPulseClock } from '../../../src/ui/helpers/pulseClock'

describe('pulseClock', () => {
  afterEach(() => {
    vi.useRealTimers()
    document.documentElement.classList.remove(PULSE_CLASS)
  })

  it('dims and brightens the status dots once a beat, not every frame', () => {
    vi.useFakeTimers()
    const stop = startPulseClock()
    expect(document.documentElement.classList.contains(PULSE_CLASS)).toBe(false)
    vi.advanceTimersByTime(PULSE_EVERY_MS)
    expect(document.documentElement.classList.contains(PULSE_CLASS)).toBe(true)
    vi.advanceTimersByTime(PULSE_EVERY_MS)
    expect(document.documentElement.classList.contains(PULSE_CLASS)).toBe(false)
    stop()
  })

  it('leaves the dots bright once stopped', () => {
    vi.useFakeTimers()
    const stop = startPulseClock()
    vi.advanceTimersByTime(PULSE_EVERY_MS)
    stop()
    expect(document.documentElement.classList.contains(PULSE_CLASS)).toBe(false)
    vi.advanceTimersByTime(PULSE_EVERY_MS * 3)
    expect(document.documentElement.classList.contains(PULSE_CLASS)).toBe(false)
  })

  it('beats slowly enough to cost nothing', () => {
    expect(PULSE_EVERY_MS).toBeGreaterThanOrEqual(700)
  })
})
