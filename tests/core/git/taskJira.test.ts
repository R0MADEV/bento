import { describe, it, expect } from 'vitest'
import { parseAheadBehind } from '../../../src/core/git/taskJira'

describe('parseAheadBehind', () => {
  it('parses "left<TAB>right" from rev-list --left-right --count', () => {
    // left = behind (commits in base not in HEAD), right = ahead
    expect(parseAheadBehind('3\t2')).toEqual({ behind: 3, ahead: 2 })
  })

  it('handles spaces instead of tab', () => {
    expect(parseAheadBehind('0 5')).toEqual({ behind: 0, ahead: 5 })
  })

  it('returns zeros for empty/garbage', () => {
    expect(parseAheadBehind('')).toEqual({ behind: 0, ahead: 0 })
    expect(parseAheadBehind('nope')).toEqual({ behind: 0, ahead: 0 })
  })
})
