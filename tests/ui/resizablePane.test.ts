import { describe, expect, it } from 'vitest'
import { nextPaneWidth } from '../../src/ui/resizablePane'

describe('nextPaneWidth', () => {
  const limits = { minWidth: 100, maxWidth: 500 }

  it('grows a left pane when dragged right', () => {
    expect(nextPaneWidth(200, 50, 'left', limits)).toBe(250)
  })

  it('grows a right pane when dragged left', () => {
    expect(nextPaneWidth(200, -50, 'right', limits)).toBe(250)
  })

  it('shrinks a right pane when dragged right', () => {
    expect(nextPaneWidth(200, 50, 'right', limits)).toBe(150)
  })

  it('clamps to the limits', () => {
    expect(nextPaneWidth(200, -400, 'right', limits)).toBe(500)
    expect(nextPaneWidth(200, 400, 'right', limits)).toBe(100)
  })
})
