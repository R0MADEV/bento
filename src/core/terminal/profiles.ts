import { invoke } from '@tauri-apps/api/core'

// Terminal profiles live in the store shared with the daemon
// (`bento_core::profiles`): the shell you pick here is the one the phone
// opens with. They used to be browser-only, so outside this app they didn't exist.
//
// Kept in memory while in use, because the panel paints them and reading the
// store on every render would be one call per frame; writes do go to the store.

export interface TerminalProfile {
  id: string
  name: string
  shell: string
  theme: string
  fontSize: number
  fontFamily?: string
}

const LEGACY_KEY = 'bento.terminal.profiles'

let profiles: TerminalProfile[] = []

/// Fetches the profiles from the store. Whatever was in the browser is moved
/// once and deleted there, so deleting a profile doesn't resurrect it.
export async function loadProfilesFromStore(): Promise<void> {
  profiles = await invoke<TerminalProfile[]>('terminal_profiles_get').catch(() => [])
  if (profiles.length) return
  const legacy = readLegacy()
  if (!legacy.length) return
  profiles = legacy
  await persist()
  localStorage.removeItem(LEGACY_KEY)
}

function readLegacy(): TerminalProfile[] {
  try { return JSON.parse(localStorage.getItem(LEGACY_KEY) ?? '[]') as TerminalProfile[] }
  catch { return [] }
}

async function persist(): Promise<void> {
  await invoke('terminal_profiles_set', { profiles }).catch(() => {})
}

// The profile the palette asked for the next terminal. The command and the
// panel that fulfils it don't know each other —`addPanel` only carries the
// type—, so the request is left here and whoever is born next picks it up.
// Only once: if it stayed set, the next terminal would open with a profile nobody asked for.
let requested: string | null = null

export function requestProfile(id: string | null): void {
  requested = id
}

export function takeRequestedProfile(): TerminalProfile | null {
  const id = requested
  requested = null
  return profiles.find(profile => profile.id === id) ?? null
}

export function loadProfiles(): TerminalProfile[] {
  return profiles
}

export function saveProfiles(next: TerminalProfile[]): void {
  profiles = next
  void persist()
}

export function addProfile(p: Omit<TerminalProfile, 'id'>): TerminalProfile {
  // With the time as id, two profiles created in the same millisecond got
  // the same one, and deleting one took both with it.
  const profile = { ...p, id: crypto.randomUUID() }
  saveProfiles([...profiles, profile])
  return profile
}

export function removeProfile(id: string): void {
  saveProfiles(profiles.filter(p => p.id !== id))
}
