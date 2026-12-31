import { describe, expect, it, vi } from 'vitest'
import { createKeyedInstances } from '../../../src/core/web/keyedInstances'

describe('one instance per key', () => {
  it('makes a key its instance once and hands the same one back after', () => {
    const make = vi.fn((key: string) => ({ key, dispose: vi.fn() }))
    const instances = createKeyedInstances(make)
    const first = instances.get('/w/a')
    expect(instances.get('/w/a')).toBe(first)
    expect(make).toHaveBeenCalledTimes(1)
  })

  it('tells a new instance from one handed back', () => {
    const instances = createKeyedInstances((key: string) => ({ key, dispose: vi.fn() }))
    expect(instances.take('/w/a').isNew).toBe(true)
    expect(instances.take('/w/a').isNew).toBe(false)
  })

  it('keeps the instances of different keys apart', () => {
    const instances = createKeyedInstances((key: string) => ({ key, dispose: vi.fn() }))
    expect(instances.get('/w/a')).not.toBe(instances.get('/w/b'))
  })

  it('disposes a forgotten key and makes it anew when asked again', () => {
    const instances = createKeyedInstances((key: string) => ({ key, dispose: vi.fn() }))
    const first = instances.get('/w/a')
    instances.forget('/w/a')
    expect(first.dispose).toHaveBeenCalled()
    expect(instances.get('/w/a')).not.toBe(first)
  })

  it('disposes every instance it holds', () => {
    const instances = createKeyedInstances((key: string) => ({ key, dispose: vi.fn() }))
    const a = instances.get('/w/a')
    const b = instances.get('/w/b')
    instances.disposeAll()
    expect(a.dispose).toHaveBeenCalled()
    expect(b.dispose).toHaveBeenCalled()
  })
})
