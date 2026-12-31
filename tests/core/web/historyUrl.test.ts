import { describe, it, expect } from 'vitest'
import { historyUrl, scrubHistory } from '../../../src/core/web/historyUrl'

describe('historyUrl', () => {
  it('keeps no secret a page carries in its address: tokens, codes, passwords', () => {
    expect(historyUrl('http://localhost:33100/brand/?target=1&token=abc')).toBe('http://localhost:33100/brand/?target=1')
    expect(historyUrl('https://a.com/cb?code=xyz&state=1&access_token=t')).toBe('https://a.com/cb?state=1')
    expect(historyUrl('https://a.com/?Password=p&apikey=k&jwt=j')).toBe('https://a.com/')
  })

  it('keeps an address with nothing secret as it is', () => {
    expect(historyUrl('https://docs.rs/tauri?search=webview')).toBe('https://docs.rs/tauri?search=webview')
  })

  it('drops the fragment where some logins put their token', () => {
    expect(historyUrl('https://a.com/app#access_token=t&x=1')).toBe('https://a.com/app')
  })

  it('leaves something that is not an address alone', () => {
    expect(historyUrl('not a url')).toBe('not a url')
  })
})

describe('scrubHistory', () => {
  it('cleans the secrets out of a history kept before they were left out', () => {
    const kept = [{ url: 'http://localhost:1/brand/?target=1&token=abc', visitedAt: 2 }, { url: 'https://a.com/', visitedAt: 1 }]
    expect(scrubHistory(kept)).toEqual([{ url: 'http://localhost:1/brand/?target=1', visitedAt: 2 }, { url: 'https://a.com/', visitedAt: 1 }])
  })
})
