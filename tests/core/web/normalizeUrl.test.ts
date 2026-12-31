import { describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { normalizeUrl, resolveTargetUrl } from '../../../src/core/web/normalizeUrl'

// What an address opens is the core's to say (`bento_core::web_url`), by the
// same rule that trusts a local server's certificate: the panel only asks.
describe('an address typed in the browser', () => {
  it('opens what the core says it opens', async () => {
    invokeMock.mockResolvedValueOnce('http://dev.irontec/x')
    expect(await normalizeUrl('dev.irontec/x')).toBe('http://dev.irontec/x')
    expect(invokeMock).toHaveBeenCalledWith('web_normalize_url', { input: 'dev.irontec/x' })
  })

  it('acts on the loaded page or the typed address, as the core says', async () => {
    invokeMock.mockResolvedValueOnce('https://loaded.com')
    expect(await resolveTargetUrl('https://loaded.com', 'typed.com')).toBe('https://loaded.com')
    expect(invokeMock).toHaveBeenLastCalledWith('web_target_url', { loaded: 'https://loaded.com', typed: 'typed.com' })
  })
})
