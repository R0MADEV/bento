import type { ChannelRepository } from '../ports/ChannelRepository'
import type { ChannelData, Category, Country, Channel } from '../core/channel/Channel'
import { parseM3U } from '../core/channel/parseM3U'

// Reads an M3U playlist (text, bundled with the app) and adapts it to Bento's model.
export class M3UChannelRepository implements ChannelRepository {
  constructor(private readonly m3uText: string) {}

  async fetchAll(): Promise<ChannelData> {
    const channels = parseM3U(this.m3uText)
    return {
      channels,
      categories: this.categoriesFrom(channels),
      countries: this.zonesFrom(channels),
    }
  }

  private categoriesFrom(channels: Channel[]): Category[] {
    const groups = new Set<string>()
    for (const c of channels) {
      for (const g of c.categories) groups.add(g)
    }
    const categories: Category[] = []
    for (const g of [...groups].sort()) categories.push({ id: g, name: g })
    return categories
  }

  // The geographic "zone" is reused in the country filter (Channel.country)
  private zonesFrom(channels: Channel[]): Country[] {
    const zones = new Set<string>()
    for (const c of channels) {
      if (!c.country) continue
      zones.add(c.country)
    }
    const countries: Country[] = []
    for (const z of [...zones].sort()) countries.push({ code: z, name: z, flag: '' })
    return countries
  }
}
