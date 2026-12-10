import type { Channel } from './Channel'
import { normalizeGroup } from './normalizeGroup'

const attr = (line: string, name: string): string =>
  new RegExp(`${name}="([^"]*)"`).exec(line)?.[1] ?? ''

// Parses an M3U playlist (#EXTINF + url) into Bento's channel list.
export function parseM3U(text: string): Channel[] {
  const channels: Channel[] = []
  let pending: { name: string; logo: string; group: string } | null = null

  for (const rawLine of text.split('\n')) {
    const line = rawLine.trim()
    if (!line) continue
    if (line.startsWith('#EXTINF')) {
      pending = {
        name: line.slice(line.lastIndexOf(',') + 1).trim(),
        logo: attr(line, 'tvg-logo'),
        group: attr(line, 'group-title'),
      }
      continue
    }
    if (line.startsWith('#')) continue
    if (!pending) continue

    const { category, country } = normalizeGroup(pending.group)
    channels.push({
      id: line,
      name: pending.name || line,
      logo: pending.logo,
      country,
      categories: category ? [category] : [],
      streamUrl: line,
    })
    pending = null
  }

  return channels
}
