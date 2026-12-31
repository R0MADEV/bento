import type { HistoryEntry } from './history'
// The web panel keeps every address visited, on disk, to suggest it again. An
// address may carry a secret (an impersonation token, an OAuth code or token,
// a password): what is kept is the address without them, and without the
// fragment, where some logins put their token.
const SECRETS = new Set([
  'token', 'access_token', 'id_token', 'refresh_token', 'code', 'jwt', 'auth',
  'password', 'passwd', 'pwd', 'secret', 'apikey', 'api_key', 'key', 'session',
])

export function historyUrl(address: string): string {
  let url: URL
  try {
    url = new URL(address)
  } catch {
    return address
  }
  url.hash = ''
  const kept = new URLSearchParams()
  for (const [name, value] of url.searchParams) {
    if (!SECRETS.has(name.toLowerCase())) kept.append(name, value)
  }
  url.search = kept.toString()
  return url.toString()
}

// A history kept before secrets were left out is cleaned when it is read.
export function scrubHistory(entries: HistoryEntry[]): HistoryEntry[] {
  const clean: HistoryEntry[] = []
  for (const entry of entries) clean.push({ ...entry, url: historyUrl(entry.url) })
  return clean
}
