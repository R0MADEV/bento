import type { ChannelRepository } from '../ports/ChannelRepository'
import type { ChannelData, Category, Country, Channel } from '../core/channel/Channel'
import { parseM3U } from '../core/channel/parseM3U'

// Reads an M3U playlist (text, bundled with the app) and adapts it to Bento's model.
// The playlist may be the text itself or how to read it: the bundled one is
// read the first time the TV panel asks, not before the first window.
export class M3UChannelRepository implements ChannelRepository {
  private text: Promise<string> | null = null

  constructor(private readonly m3u: string | (() => Promise<string>)) {}

  private playlist(): Promise<string> {
    const m3u = this.m3u
    this.text ??= typeof m3u === 'string' ? Promise.resolve(m3u) : m3u()
    return this.text
  }

  async fetchAll(): Promise<ChannelData> {
    const channels = parseM3U(await this.playlist())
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
