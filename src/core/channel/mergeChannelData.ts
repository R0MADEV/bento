import type { Channel, ChannelData, Country, Category } from './Channel'

// Merges several channel sources into a single ChannelData.
export function mergeChannelData(sources: ChannelData[]): ChannelData {
  const channels: Channel[] = []
  const countryByCode = new Map<string, Country>()
  for (const source of sources) {
    for (const channel of source.channels) channels.push(channel)
    for (const country of source.countries) {
      if (countryByCode.has(country.code)) continue
      countryByCode.set(country.code, country)
    }
  }

  const categoryIds = new Set<string>()
  for (const channel of channels) {
    for (const id of channel.categories) categoryIds.add(id)
  }
  const categories: Category[] = []
  for (const id of [...categoryIds].sort()) categories.push({ id, name: id })

  return { channels, countries: [...countryByCode.values()], categories }
}
