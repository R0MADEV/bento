import { describe, it, expect } from 'vitest'
import { followedUrl } from '../../../src/core/web/followedUrl'

describe('followedUrl', () => {
  it('follows a page the user reached by clicking inside the web', () => {
    expect(followedUrl('https://a.com/', 'https://a.com/docs')).toBe('https://a.com/docs')
  })

  it('returns nothing when the page is the one already shown', () => {
    expect(followedUrl('https://a.com/', 'https://a.com/')).toBeUndefined()
  })

  it('ignores pages that are not web addresses, like about:blank', () => {
    expect(followedUrl('https://a.com/', 'about:blank')).toBeUndefined()
  })

  it('ignores a load that has no url', () => {
    expect(followedUrl('https://a.com/', '')).toBeUndefined()
  })
})
