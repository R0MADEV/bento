import type { Channel, RawChannel, Stream, Logo } from './Channel'
import { translateCategory } from './translate'

// Builds the playable list from the streams (they always have a url),
// enriching it with channel data (country, categories) and its logo.
// Categories are translated to Spanish so they can be merged with other sources.
export function buildChannels(streams: Stream[], channels: RawChannel[], logos: Logo[]): Channel[] {
  const channelById = new Map(channels.map(c => [c.id, c]))
  const logoByChannel = new Map<string, string>()
  for (const l of logos) {
    if (!l.channel) continue
    logoByChannel.set(l.channel, l.url)
  }

  const playable: Channel[] = []
  for (const s of streams) {
    if (!s.url) continue
    const channel = s.channel ? channelById.get(s.channel) : undefined
    playable.push({
      id: s.url,
      name: s.title ?? channel?.name ?? s.channel ?? 'Sin nombre',
      logo: s.channel ? (logoByChannel.get(s.channel) ?? '') : '',
      country: channel?.country ?? '',
      categories: (channel?.categories ?? []).map(translateCategory),
      streamUrl: s.url,
    })
  }
  return playable
}
