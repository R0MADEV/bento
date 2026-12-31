import { invoke } from '@tauri-apps/api/core'

// What an address typed in Bento's browser opens, and what to act on: the
// core decides both (`bento_core::web_url`), by the same rule that trusts a
// local server's certificate; the panel only asks.

export function normalizeUrl(input: string): Promise<string> {
  return invoke<string>('web_normalize_url', { input })
}

// The URL to act on: the loaded page, or the typed-but-not-navigated value.
export function resolveTargetUrl(loaded: string, typed: string): Promise<string> {
  return invoke<string>('web_target_url', { loaded, typed })
}
