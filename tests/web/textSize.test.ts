// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it } from 'vitest'

// A phone has no Cmd + / −: each section of the page has its own A− / A+,
// which scales only that section's text and is remembered.
const source = readFileSync('daemon/bento-daemon/src/remote/web/text-size.js', 'utf8')
const css = readFileSync('daemon/bento-daemon/src/remote/web/shared.css', 'utf8')

interface TextSize {
  nextTextScale: (scale: number, step: 'up' | 'down' | 'reset') => number
  mountTextSizes: () => void
  textScaleOf: (key: string) => number
}

function load(): TextSize {
  document.body.innerHTML = `
    <div id="head"><span class="ts-ctl" data-for="review.runs"></span></div>
    <div id="runs" data-text-section="review.runs" style="flex:1"><div>fila</div></div>
    <div id="other" data-text-section="review.files"><div>fichero</div></div>`
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return globalThis as unknown as TextSize
}

const byId = (id: string) => document.getElementById(id) as HTMLElement
const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('.ts-ctl button')].find(b => b.dataset.step === label)!

describe('text size per section on the phone', () => {
  beforeEach(() => { localStorage.clear() })

  it('steps by tenths between 80 % and 200 %, and resets to 100 %', () => {
    const page = load()
    expect(page.nextTextScale(1, 'up')).toBe(1.1)
    expect(page.nextTextScale(1, 'down')).toBe(0.9)
    expect(page.nextTextScale(2, 'up')).toBe(2)
    expect(page.nextTextScale(0.8, 'down')).toBe(0.8)
    expect(page.nextTextScale(1.7, 'reset')).toBe(1)
  })

  it('A+ scales only its own section and remembers it', () => {
    const page = load()
    page.mountTextSizes()
    button('up').click()
    expect(byId('runs').style.getPropertyValue('--section-font-scale')).toBe('1.1')
    expect(byId('other').style.getPropertyValue('--section-font-scale')).toBe('')
    expect(page.textScaleOf('review.runs')).toBe(1.1)
    expect(localStorage.getItem('bento.textScale.review.runs')).toBe('1.1')
  })

  it('the section keeps its box: only what is inside it is scaled', () => {
    const page = load()
    page.mountTextSizes()
    const flexBefore = byId('runs').style.flex
    button('up').click()
    expect(byId('runs').style.flex).toBe(flexBefore)
    expect(byId('runs').style.getPropertyValue('zoom')).toBe('')
    expect(css).toMatch(/\[data-text-section\]\s*>\s*\*\s*\{[^}]*zoom:\s*var\(--section-font-scale/)
  })

  it('a section opens at the size it was left at', () => {
    localStorage.setItem('bento.textScale.review.runs', '1.4')
    const page = load()
    page.mountTextSizes()
    expect(byId('runs').style.getPropertyValue('--section-font-scale')).toBe('1.4')
  })

  it('tells whoever draws by itself (the terminal) its new size', () => {
    const page = load()
    let heard: { key: string, scale: number } | null = null
    window.addEventListener('bento:text-scale', event => { heard = (event as CustomEvent).detail })
    page.mountTextSizes()
    button('up').click()
    expect(heard).toEqual({ key: 'review.runs', scale: 1.1 })
  })
})
