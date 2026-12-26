// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { appendKept } from '../../../src/panels/docker/logTail'

// A chatty container followed for an hour is hundreds of thousands of lines:
// only the last ones are kept on screen.
describe('a live log on screen', () => {
  it('keeps only its last lines', () => {
    const pre = document.createElement('pre')
    for (let index = 1; index <= 2_500; index += 1) appendKept(pre, `line ${index}`, 2_000)
    expect(pre.childNodes.length).toBe(2_000)
    expect(pre.firstChild?.textContent).toBe('line 501\n')
    expect(pre.lastChild?.textContent).toBe('line 2500\n')
  })

  it('keeps everything while under the limit', () => {
    const pre = document.createElement('pre')
    appendKept(pre, 'one', 10)
    appendKept(pre, 'two', 10)
    expect(pre.textContent).toBe('one\ntwo\n')
  })
})
