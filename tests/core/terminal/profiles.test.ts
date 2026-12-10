import { beforeEach, describe, it, expect, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(async () => null as unknown) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { addProfile, loadProfiles, loadProfilesFromStore, removeProfile, requestProfile, saveProfiles, takeRequestedProfile } from '../../../src/core/terminal/profiles'

const makeLocalStorage = () => {
  const store = new Map<string, string>()
  return {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => { store.set(k, v) },
    removeItem: (k: string) => { store.delete(k) },
    clear: () => { store.clear() },
  }
}

// The store shared with the daemon, as the commands see it.
function fakeStore(initial: unknown[] = []) {
  let saved = [...initial]
  mocks.invoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === 'terminal_profiles_get') return saved
    if (cmd === 'terminal_profiles_set') { saved = (args as { profiles: unknown[] }).profiles; return null }
    return null
  })
  return () => saved
}

const dev = { name: 'Dev', shell: '/bin/zsh', theme: 'tokyo-night', fontSize: 14 }

describe('profiles', () => {
  beforeEach(() => {
    vi.useRealTimers()
    vi.stubGlobal('localStorage', makeLocalStorage())
    fakeStore()
  })

  it('with no saved profiles there are none', async () => {
    await loadProfilesFromStore()
    expect(loadProfiles()).toEqual([])
  })

  it('reads the ones in the shared store', async () => {
    fakeStore([{ id: 'a', ...dev }])

    await loadProfilesFromStore()

    expect(loadProfiles()).toEqual([{ id: 'a', ...dev }])
  })

  it('what is added here is seen by the daemon, which is what opens from the phone', async () => {
    const saved = fakeStore()
    await loadProfilesFromStore()

    const added = addProfile(dev)

    expect(added).toMatchObject(dev)
    expect(saved()).toEqual([added])
  })

  it('deleting removes the one you name and keeps the rest', async () => {
    const saved = fakeStore()
    await loadProfilesFromStore()
    const a = addProfile(dev)
    const b = addProfile({ name: 'Prod', shell: '/bin/bash', theme: 'black', fontSize: 12 })

    removeProfile(a.id)

    expect(loadProfiles()).toEqual([b])
    expect(saved()).toEqual([b])
  })

  it('moves whatever was in the browser once and deletes it there', async () => {
    // Profiles from before there was a store are not lost; and once they are
    // deleted from here they do not come back on the next start.
    localStorage.setItem('bento.terminal.profiles', JSON.stringify([{ id: 'viejo', ...dev }]))
    const saved = fakeStore()

    await loadProfilesFromStore()

    expect(loadProfiles()).toEqual([{ id: 'viejo', ...dev }])
    expect(saved()).toEqual([{ id: 'viejo', ...dev }])
    expect(localStorage.getItem('bento.terminal.profiles')).toBeNull()
  })

  it('a store that does not answer means zero profiles, not a broken panel', async () => {
    mocks.invoke.mockImplementation(async () => { throw new Error('sin daemon') })

    await loadProfilesFromStore()

    expect(loadProfiles()).toEqual([])
  })

  it('saving the whole list leaves it as it is', async () => {
    const saved = fakeStore()
    await loadProfilesFromStore()

    saveProfiles([{ id: 'a', ...dev }])

    expect(loadProfiles()).toEqual([{ id: 'a', ...dev }])
    expect(saved()).toEqual([{ id: 'a', ...dev }])
  })
})

describe('the profile the palette asks for', () => {
  beforeEach(() => { fakeStore() })

  it('the next terminal that opens picks it up, only once', async () => {
    fakeStore([{ id: 'a', ...dev }])
    await loadProfilesFromStore()

    requestProfile('a')

    // The palette asks for "Terminal: Dev" and the newborn terminal applies it;
    // the next one does not, or it would open with a profile nobody asked for.
    expect(takeRequestedProfile()).toEqual({ id: 'a', ...dev })
    expect(takeRequestedProfile()).toBeNull()
  })

  it('a profile that no longer exists asks for nothing', async () => {
    await loadProfilesFromStore()

    requestProfile('borrado')

    expect(takeRequestedProfile()).toBeNull()
  })
})
