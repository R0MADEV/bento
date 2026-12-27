import { describe, expect, it, vi } from 'vitest'
import { M3UChannelRepository } from '../../src/adapters/M3UChannelRepository'

const PLAYLIST = '#EXTM3U\n#EXTINF:-1 group-title="News",Canal\nhttp://example.test/stream.m3u8\n'

// The bundled playlist (144 KB) was part of what loaded before the first
// window, for a TV panel that may never be opened.
describe('a playlist read when the TV panel asks', () => {
  it('reads the playlist only on the first fetch, and once', async () => {
    const read = vi.fn(async () => PLAYLIST)
    const repo = new M3UChannelRepository(read)
    expect(read).not.toHaveBeenCalled()

    const first = await repo.fetchAll()
    await repo.fetchAll()

    expect(read).toHaveBeenCalledTimes(1)
    expect(first.channels.length).toBe(1)
  })

  it('still takes the text itself', async () => {
    expect((await new M3UChannelRepository(PLAYLIST).fetchAll()).channels.length).toBe(1)
  })
})
