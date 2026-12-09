import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setBackend } from '../../src/core/transport'
import { getAppLocale, setAppLocale } from '../../src/i18n'
import { adoptCoreLocale, changeLocale } from '../../src/i18n/coreLocale'

/** A core that keeps `saved` and records what it is told to keep. */
function fakeCore(saved: string | null) {
  const stored: string[] = []
  setBackend({
    async call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
      if (cmd === 'locale_get') return saved as T
      if (cmd === 'locale_set') stored.push(String(args?.locale))
      return undefined as T
    },
  })
  return stored
}

describe('the desktop language shared with the core', () => {
  beforeEach(() => setAppLocale('es'))
  afterEach(() => setBackend(null))

  it('takes the language the core keeps and asks for a reload', async () => {
    fakeCore('en')
    expect(await adoptCoreLocale()).toBe(true)
    expect(getAppLocale()).toBe('en')
  })

  it('does nothing when both already agree', async () => {
    const stored = fakeCore('es')
    expect(await adoptCoreLocale()).toBe(false)
    expect(stored).toEqual([])
  })

  it('hands its own language to a core that keeps none yet', async () => {
    const stored = fakeCore(null)
    expect(await adoptCoreLocale()).toBe(false)
    expect(stored).toEqual(['es'])
    expect(getAppLocale()).toBe('es')
  })

  it('keeps its own language when the core cannot be reached', async () => {
    setBackend({ call: () => Promise.reject(new Error('down')) })
    expect(await adoptCoreLocale()).toBe(false)
    expect(getAppLocale()).toBe('es')
  })

  it('a change is saved in the core before the reload', async () => {
    const stored = fakeCore('es')
    const reload = vi.fn(() => expect(stored).toEqual(['en']))
    await changeLocale('en', reload)
    expect(getAppLocale()).toBe('en')
    expect(reload).toHaveBeenCalledOnce()
  })
})
