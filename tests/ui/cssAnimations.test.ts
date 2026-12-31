import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

// The compositor moves opacity and transform on the GPU. Any other animated
// property (box-shadow, background, width…) makes WebKit repaint the layer —
// and every text around it — on every frame, for as long as it runs. The
// status dots pulse forever, so one such property costs CPU while idle.
const COMPOSITED = new Set(['opacity', 'transform'])

function keyframeBlocks(css: string): Array<{ name: string; body: string }> {
  const blocks: Array<{ name: string; body: string }> = []
  const head = /@keyframes\s+([\w-]+)\s*\{/g
  for (let match = head.exec(css); match; match = head.exec(css)) {
    let depth = 1
    let at = head.lastIndex
    while (depth > 0 && at < css.length) {
      if (css[at] === '{') depth++
      if (css[at] === '}') depth--
      at++
    }
    blocks.push({ name: match[1], body: css.slice(head.lastIndex, at - 1) })
  }
  return blocks
}

function animatedProperties(body: string): string[] {
  const properties: string[] = []
  for (const declaration of body.matchAll(/([\w-]+)\s*:/g)) {
    properties.push(declaration[1])
  }
  return properties
}

describe('css animations', () => {
  const blocks = keyframeBlocks(readFileSync('src/styles.css', 'utf8'))

  it('finds the keyframes in the stylesheet', () => {
    expect(blocks.map(b => b.name)).toContain('spin')
  })

  it.each(blocks)('$name animates only what the compositor moves', ({ body }) => {
    const repainting = animatedProperties(body).filter(p => !COMPOSITED.has(p))
    expect(repainting).toEqual([])
  })

  it('keeps the status dots off any per-frame animation: they blink by the slow pulse clock', () => {
    const css = readFileSync('src/styles.css', 'utf8')
    expect(css).not.toContain('animation: agent-pulse')
    expect(css).toContain('html.bento-pulse-dim')
  })

  it('parses: every brace closes and no keyframe step is left outside its @keyframes', () => {
    const css = readFileSync('src/styles.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
    let depth = 0
    let keyframesDepth = -1
    for (const line of css.split('\n')) {
      if (/@keyframes/.test(line)) keyframesDepth = depth
      const isStep = /^\s*(\d+%|from|to)(\s*,\s*\d+%)*\s*\{/.test(line)
      const inKeyframes = keyframesDepth >= 0 && depth > keyframesDepth
      expect(isStep && !inKeyframes, line).toBe(false)
      for (const char of line) {
        if (char === '{') depth++
        if (char === '}') depth--
      }
      expect(depth, line).toBeGreaterThanOrEqual(0)
      if (keyframesDepth >= 0 && depth <= keyframesDepth) keyframesDepth = -1
    }
    expect(depth).toBe(0)
  })
})
